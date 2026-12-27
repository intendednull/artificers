//! Coarse-grid deterministic, integer-only 2D gas/fluid simulation.
//!
//! Strictly obeys `AGENTS.md` rule 1 / tech §2.2:
//! - No floats (`f32`/`f64`), no `HashMap`/`HashSet`, no `std::time`, no `rand`, no threads.
//! - Fixed `64×36` coarse grid (`1/8` of `512×288`), `FX_ONE = 256` fixed-point velocity,
//!   12-bit densities (`0..=4096`), compact `i16`/`u16`/`u8` state (~51 KB while active).
//! - White inert vapor and four reactive gas species (`Miasma`, `Brine`, `Ether`, `Steam`) plus transient
//!   `flame` combustion waves and `gust` wind tracers, each with its own buoyancy, diffusion,
//!   decay, actor/projectile forces, status effects, and chain-reaction chemistry.
//! - Optional `Option<GasField>` on `State`: completely `None` when idle so non-gas turns
//!   pay zero CPU, zero snapshot bytes, and zero hash cost.

mod phenomena;
mod reactions;
mod rows;
use phenomena::{Infusion, Phenomena, most_of};
pub(super) use reactions::WISP;
use rows::{Flow, INNER, Rows, grid_mut, moving, near, nonzero, pop, spread, union, visit};
use serde::{Deserialize, Serialize};

use crate::cell::{Cell, CellFlags};
use crate::fixed::FX_ONE;
use crate::sim::actors::{Harm, NO_SEAT, clamp_speed, seat};
use crate::sim::ca::{GAS_BLOCKED, GAS_FLAMMABLE, GAS_HOT, MatInfo, cell_rng, tick_key};
use crate::sim::{CHUNK, DIRTY_GAS, MAX_SEATS, Sim, status};
use crate::tables::{FieldReactions, GasSpecies, ReactionVerb, StatusKind, VaporChannel};
use crate::{ARTIFICER_H, DamageCause, DamageKind, MatId, STATUS_KINDS, SeatId, SimEvent};

/// Coarse fluid grid dimensions (`1/8` of `512×288`).
pub const GAS_W: u16 = 64;
pub const GAS_H: u16 = 36;
pub const GAS_N: usize = 64 * 36;

/// Density scale (`0..=4096`). Preserves thin wisps without integer-truncation fadeout.
pub const GAS_DENS_MAX: u16 = 4096;
/// A wispy visible edge still matters to a When Near watch.
pub(super) const CLOUD_EDGE: u16 = 200;
const BURN_DENSITY: u16 = 900;
const SCALD_DENSITY: u16 = 1100;
const CHOKE_DENSITY: u16 = 900;
/// Damage per tick of dense flame, steam and ordinary heavy clouds.
pub const CLOUD_DAMAGE: [(&str, u16, DamageKind); 3] = [
    ("flame cloud", 5, DamageKind::Burn),
    ("steam cloud", 4, DamageKind::Burn),
    ("brine cloud", 4, DamageKind::Choke),
];
/// How long the gas runs after a Gust Wave while the world stands.
pub(super) const GUST_TICKS: u8 = 60;
/// Shock per tick from touching charged mist or its own final pulse, before Wet.
pub const CHARGED_MIST: u16 = 2;
/// Health that lightning running through a conducting fog takes in one [`crate::DAMAGE_TICK`], however often it
/// strikes, before the double for a wet target.
pub const FOG_LIGHTNING: u16 = 5;
/// Hard velocity clamp in fixed-point coarse cells/tick (`4.0` cells/tick).
pub const MAX_VEL: i32 = 4 * FX_ONE;
/// Hard pressure clamp (prevents runaway on extreme blasts).
pub const MAX_PRESS: i32 = 64 * FX_ONE;
/// Red-Black Gauss-Seidel pressure iterations per tick.
const GS_ITERS: usize = 6;
/// Vorticity confinement strength (integer fixed-point multiplier for tight rolling billows).
const VORT_EPS: i32 = 125;
/// Minimum peak density/velocity before the field goes back to sleep (`None`).
const SLEEP_DENS: u16 = 10;
const SLEEP_VEL: i32 = 4;
/// Deterministic obstacle-mask refresh cadence (ticks) while gas is active (Opus S3).
const MASK_RESYNC_TICKS: u32 = 8;
/// Per-tick cap on CA ignitions / snow flakes spawned by gas reactions (bounded work).
const MAX_CA_IGNITES_PER_TICK: usize = 32;
const MAX_SNOW_SPAWNS_PER_TICK: usize = 24;
/// Maximum cells visited during a single `Brine` lightning conductance wave.
const BRINE_ARC_FLOOD_CAP: usize = crate::view::Discharge::CELLS;
const SALT_GAS: u64 = 0x4741_535F_4649_454C;

/// Internal fluid channels. The old species are still used by legacy books
/// and reactions. Neutral vapor has no fuel, while an active flame consumes
/// any volatile species it encounters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Vapor {
    Reactive(GasSpecies),
    Neutral,
    Burning,
}

impl From<VaporChannel> for Vapor {
    fn from(channel: VaporChannel) -> Self {
        match channel {
            VaporChannel::Neutral => Self::Neutral,
            VaporChannel::Flame => Self::Burning,
            VaporChannel::Fuel => Self::Reactive(GasSpecies::Miasma),
            VaporChannel::Heavy => Self::Reactive(GasSpecies::Brine),
            VaporChannel::Buoyant => Self::Reactive(GasSpecies::Ether),
            VaporChannel::Steam => Self::Reactive(GasSpecies::Steam),
        }
    }
}

impl Vapor {
    pub(super) fn for_node(node: &super::spell::Node, species: GasSpecies) -> Self {
        if node.neutral_gas {
            Self::Neutral
        } else if node.burning_gas {
            Self::Burning
        } else {
            Self::Reactive(species)
        }
    }
}

/// Read-only snapshot exposed to the client renderer (decoupled presentation layer).
#[derive(Clone, Debug)]
pub struct GasSnapshot {
    pub w: u16,
    pub h: u16,
    pub tick: u32,
    pub vx: Vec<i16>,
    pub vy: Vec<i16>,
    /// Material ID of the dominant infused plume, or zero.
    pub flavor: Vec<u8>,
    /// Material ID of the mist (`brine`) in each cell, whatever else is in it, or zero. That is what it does to a
    /// player. Empty while no mist has an element.
    pub mist: Vec<u8>,
    pub neutral: Vec<u16>,
    pub miasma: Vec<u16>,
    pub brine: Vec<u16>,
    pub ether: Vec<u16>,
    pub steam: Vec<u16>,
    pub flame: Vec<u16>,
    pub gust: Vec<u16>,
}

impl GasSnapshot {
    /// Coarse-cell silhouette for display. The outer edge is detectable
    /// vapor. A second, hotter edge indicates direct contact damage.
    pub fn cloud_contact(&self, cell: usize) -> (bool, bool) {
        let at = |a: &[u16]| a.get(cell).copied().unwrap_or(0);
        let flame = at(&self.flame);
        let steam = at(&self.steam);
        let mist = at(&self.brine);
        let visible = [
            flame,
            steam,
            mist,
            at(&self.ether),
            at(&self.neutral),
            at(&self.miasma),
        ]
        .into_iter()
        .any(|d| d >= CLOUD_EDGE);
        (
            visible,
            flame >= BURN_DENSITY || mist >= CHOKE_DENSITY || steam >= SCALD_DENSITY,
        )
    }
}

// Test hooks: force a full resample on every sync, and count coarse cells a sync skipped.
#[cfg(test)]
thread_local! {
    static FULL_GAS_SYNC: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
    static SKIPPED_GAS_CELLS: core::cell::Cell<u64> = const { core::cell::Cell::new(0) };
}

/// Upper clamps of a back-trace source in fixed point (`GasField::sample_back_cell`).
const BACK_MAX_X: i32 = (GAS_W as i32 - 2) * FX_ONE + 128;
const BACK_MAX_Y: i32 = (GAS_H as i32 - 2) * FX_ONE + 128;

// `GasField::back` packs a back-trace into bytes: `x0` is the source cell (`BACK_MAX_X >> 8` at
// most) or the cell itself (`< GAS_W`), likewise `y0`; `fx` and `fy` are `& 0xFF`. Changing the
// field size or fixed-point scale must not let any of them truncate.
const _: () = assert!(
    (GAS_W as i32 - 1) <= u8::MAX as i32
        && (BACK_MAX_X >> 8) <= u8::MAX as i32
        && (GAS_H as i32 - 1) <= u8::MAX as i32
        && (BACK_MAX_Y >> 8) <= u8::MAX as i32,
    "GasField::back packs back-trace cells into u8"
);

/// The automaton chunks whose cells changed since the last gas mask sync: `Sim::chunk_dirty`
/// with its [`DIRTY_GAS`] bit, chunks per row, chunk side `CHUNK` pixels.
#[derive(Clone, Copy)]
pub(super) struct ChunkChanges<'a> {
    pub bits: &'a [u8],
    pub cw: usize,
}

impl ChunkChanges<'_> {
    /// Whether any chunk overlapping pixels `x0..x1` × `y0..y1` changed. A chunk outside the
    /// grid counts as changed.
    fn any(self, x0: usize, x1: usize, y0: usize, y1: usize) -> bool {
        let c = usize::from(CHUNK);
        for cy in y0 / c..=(y1 - 1) / c {
            for cx in x0 / c..=(x1 - 1) / c {
                if self
                    .bits
                    .get(cy * self.cw + cx)
                    .is_none_or(|b| b & DIRTY_GAS != 0)
                {
                    return true;
                }
            }
        }
        false
    }
}

/// Persistent integer-only gas simulation state + skipped reusable scratch buffers.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GasField {
    pub demo: bool,
    pub demo_tick: u32,
    pub mask_dirty: bool,
    pub last_world_w: u16,
    pub last_world_h: u16,

    // Compact persistent state (~51 KB at 64×36).
    pub(super) solid: Vec<u8>,
    pub(super) vx: Vec<i16>,
    pub(super) vy: Vec<i16>,
    pub(super) press: Vec<i16>,
    pub(super) neutral: Vec<u16>,
    pub(super) miasma: Vec<u16>,
    pub(super) brine: Vec<u16>,
    pub(super) ether: Vec<u16>,
    pub(super) steam: Vec<u16>,
    pub(super) flame: Vec<u16>,
    pub(super) gust: Vec<u16>,
    /// Seat id (`0..MAX_SEATS`) responsible for the dominant gas in each cell, or `NO_SEAT` (255).
    pub(super) owner: Vec<u8>,

    // Derived per-cell thermal / flammability markers refreshed inside `sync_mask` (Opus S4).
    // Serialized and hashed so mid-cadence snapshot restores reproduce the exact next tick.
    pub(super) hot: Vec<u8>,
    pub(super) flam_x: Vec<u16>,
    pub(super) flam_y: Vec<u16>,

    pub(super) effects: Phenomena,

    // Reusable scratch buffers (never serialized or hashed).
    #[serde(skip)]
    vx_tmp: Vec<i16>,
    #[serde(skip)]
    vy_tmp: Vec<i16>,
    #[serde(skip)]
    div: Vec<i16>,
    #[serde(skip)]
    curl: Vec<i32>,
    #[serde(skip)]
    d_tmp: Vec<u16>,
    #[serde(skip)]
    d2_tmp: Vec<u16>,
    #[serde(skip)]
    o_tmp: Vec<u8>,
    #[serde(skip)]
    cloud_tmp: Vec<Infusion>,
    #[serde(skip)]
    mist_tmp: Vec<MatId>,
    /// `solid`, `hot` and `flam_*` were computed by `sync_mask` from this sim's cells, so a later
    /// sync may resample only changed chunks. False for a new or restored field. Belt and braces:
    /// a new field also fails the size test (`last_world_w` 0) and a restored sim starts with
    /// every chunk marked changed, so the first sync after either is full regardless.
    #[serde(skip)]
    mask_synced: bool,
    /// `sample_back_cell` of the open cells that can hold gas next tick, packed `[x0, y0, fx, fy]`, for the scalar
    /// advection passes of one `step`: velocity and walls do not change between them.
    #[serde(skip)]
    back: Vec<[u8; 4]>,
    /// `back` matches the current velocity and walls (set and cleared inside `step`).
    #[serde(skip)]
    back_valid: bool,
    /// Which cells the solver still has to visit (`gas/rows.rs`).
    #[serde(skip)]
    flow: Flow,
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
            && self.neutral == o.neutral
            && self.miasma == o.miasma
            && self.brine == o.brine
            && self.ether == o.ether
            && self.steam == o.steam
            && self.flame == o.flame
            && self.gust == o.gust
            && self.owner == o.owner
            && self.hot == o.hot
            && self.flam_x == o.flam_x
            && self.flam_y == o.flam_y
            && self.effects == o.effects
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
            neutral: vec![0; GAS_N],
            miasma: vec![0; GAS_N],
            brine: vec![0; GAS_N],
            ether: vec![0; GAS_N],
            steam: vec![0; GAS_N],
            flame: vec![0; GAS_N],
            gust: vec![0; GAS_N],
            owner: vec![NO_SEAT; GAS_N],
            hot: vec![0; GAS_N],
            flam_x: vec![u16::MAX; GAS_N],
            flam_y: vec![u16::MAX; GAS_N],
            vx_tmp: vec![0; GAS_N],
            vy_tmp: vec![0; GAS_N],
            div: vec![0; GAS_N],
            curl: vec![0; GAS_N],
            d_tmp: vec![0; GAS_N],
            d2_tmp: vec![0; GAS_N],
            o_tmp: vec![NO_SEAT; GAS_N],
            cloud_tmp: Vec::new(),
            mist_tmp: Vec::new(),
            mask_synced: false,
            back: vec![[0; 4]; GAS_N],
            back_valid: false,
            flow: Flow::default(),
            effects: Phenomena::default(),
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
        if self.back.len() != GAS_N {
            self.back = vec![[0; 4]; GAS_N];
        }
        if self.hot.len() != GAS_N {
            self.hot = vec![0; GAS_N];
            self.flam_x = vec![u16::MAX; GAS_N];
            self.flam_y = vec![u16::MAX; GAS_N];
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

    /// Converts a radius in world pixels to coarse gas cells, invariant across S/M/L maps (Opus S5).
    #[inline]
    pub fn world_radius_to_gas(rad_px: i32, world_w: u16, world_h: u16) -> i32 {
        let cell_px = (i32::from(world_w).max(i32::from(world_h)) / i32::from(GAS_W)).max(1);
        (rad_px + cell_px / 2) / cell_px
    }

    /// Scales a reference-512px coarse radius to match the current world width (Opus S5).
    /// Rounds to nearest and keeps a radius floor of 2 for `ref_rad_g >= 2` so clouds never
    /// collapse into tiny 1-cell wisps on Medium (768) or Large (1024) maps.
    #[inline]
    pub fn scale_ref_radius(ref_rad_g: i32, world_w: u16) -> i32 {
        Self::scaled_radius(
            ref_rad_g,
            world_w,
            i32::from(crate::enhancement::GAS_RADIUS),
        )
    }

    fn scaled_radius(ref_rad_g: i32, world_w: u16, cap: i32) -> i32 {
        let ww = i32::from(world_w.max(1));
        let floor = if ref_rad_g >= 2 { 2 } else { 1 };
        ((ref_rad_g * 512 + ww / 2) / ww).clamp(floor, cap)
    }

    #[inline]
    fn clamp_vel(v: i32) -> i16 {
        v.clamp(-MAX_VEL, MAX_VEL) as i16
    }

    #[inline]
    fn clamp_dens(d: i32) -> u16 {
        d.clamp(0, i32::from(GAS_DENS_MAX)) as u16
    }

    /// Rebuilds the `64×36` obstacle mask AND records `hot` (Fire/Lava/BURNING) and one
    /// `flammable` pixel per cell from the real world grid (Opus S3/S4).
    pub(super) fn sync_mask(
        &mut self,
        cells: &[Cell],
        world_w: u16,
        world_h: u16,
        infos: &[MatInfo],
        changed: Option<ChunkChanges<'_>>,
    ) {
        // Resample only coarse cells whose pixels may have changed since this field's last sync.
        // Everything is resampled for a field not synced yet (new or restored), after its
        // derived markers were rebuilt, after a world size change, or without change bits.
        let changed = changed.filter(|_| {
            self.mask_synced
                && self.hot.len() == GAS_N
                && self.last_world_w == world_w
                && self.last_world_h == world_h
        });
        self.ensure_scratch();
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
                let i = Self::idx(gx, gy);
                if let Some(c) = changed
                    && !c.any(x0, x1, y0, y1)
                {
                    // Unchanged pixels sample to the stored result: only the wall clearing,
                    // which every sync applies, remains.
                    #[cfg(test)]
                    SKIPPED_GAS_CELLS.with(|n| n.set(n.get() + 1));
                    if self.solid[i] != 0 {
                        self.clear_wall(i);
                    }
                    continue;
                }
                let mut total = 0u32;
                let mut blocked = 0u32;
                let mut is_hot = 0u8;
                let mut fx = u16::MAX;
                let mut fy = u16::MAX;
                let sy = ((y1 - y0) / 3).max(1);
                let sx = ((x1 - x0) / 3).max(1);
                let mut y = y0;
                while y < y1 {
                    let row = y * ww;
                    let mut x = x0;
                    while x < x1 {
                        total += 1;
                        let cell = cells[row + x];
                        let m = cell.mat;
                        if m != MatId::AIR
                            && let Some(info) = infos.get(usize::from(m.0))
                        {
                            // One precomputed byte: phase Solid/Powder/Liquid, explosive or burns.
                            let class = info.gas_class;
                            blocked += u32::from(class & GAS_BLOCKED);
                            if class & GAS_HOT != 0 || cell.flags.contains(CellFlags::BURNING) {
                                is_hot = 1;
                            } else if fx == u16::MAX && class & GAS_FLAMMABLE != 0 {
                                fx = x as u16;
                                fy = y as u16;
                            }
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
                self.solid[i] = u8::from(is_wall);
                self.hot[i] = is_hot;
                self.flam_x[i] = fx;
                self.flam_y[i] = fy;
                if is_wall {
                    self.clear_wall(i);
                }
            }
        }
        self.mask_dirty = false;
        self.last_world_w = world_w;
        self.last_world_h = world_h;
        self.mask_synced = true;
    }

    /// No gas, motion or owner inside a wall cell (applied to every wall cell on each sync).
    fn clear_wall(&mut self, i: usize) {
        self.vx[i] = 0;
        self.vy[i] = 0;
        self.neutral[i] = 0;
        self.miasma[i] = 0;
        self.brine[i] = 0;
        self.ether[i] = 0;
        self.steam[i] = 0;
        self.flame[i] = 0;
        self.gust[i] = 0;
        self.owner[i] = NO_SEAT;
        if let Some(m) = self.effects.mists.get_mut(i) {
            *m = MatId::AIR;
        }
    }

    pub fn snapshot(&self, tick: u32) -> GasSnapshot {
        GasSnapshot {
            w: GAS_W,
            h: GAS_H,
            tick,
            vx: self.vx.clone(),
            vy: self.vy.clone(),
            flavor: if self.effects.clouds.is_empty() {
                vec![0; GAS_N]
            } else {
                self.effects
                    .clouds
                    .iter()
                    .enumerate()
                    .map(|(i, c)| c.flavor(self, i))
                    .collect()
            },
            mist: self.effects.mists.iter().map(|m| m.0).collect(),
            neutral: self.neutral.clone(),
            miasma: self.miasma.clone(),
            brine: self.brine.clone(),
            ether: self.ether.clone(),
            steam: self.steam.clone(),
            flame: self.flame.clone(),
            gust: self.gust.clone(),
        }
    }

    /// Streams canonical compact little-endian state bytes into `hasher` for `Sim::state_hash()`.
    /// Includes `press`, `solid`, `mask_dirty`, and `demo`/`demo_tick` (Opus B2).
    pub fn hash_into(&self, hasher: &mut xxhash_rust::xxh3::Xxh3) {
        #[inline]
        fn hash_le_i16(hasher: &mut xxhash_rust::xxh3::Xxh3, vals: &[i16]) {
            let mut buf = [0u8; 256];
            let mut n = 0usize;
            for &v in vals {
                let b = v.to_le_bytes();
                buf[n] = b[0];
                buf[n + 1] = b[1];
                n += 2;
                if n == buf.len() {
                    hasher.update(&buf);
                    n = 0;
                }
            }
            if n > 0 {
                hasher.update(&buf[..n]);
            }
        }
        #[inline]
        fn hash_le_u16(hasher: &mut xxhash_rust::xxh3::Xxh3, vals: &[u16]) {
            let mut buf = [0u8; 256];
            let mut n = 0usize;
            for &v in vals {
                let b = v.to_le_bytes();
                buf[n] = b[0];
                buf[n + 1] = b[1];
                n += 2;
                if n == buf.len() {
                    hasher.update(&buf);
                    n = 0;
                }
            }
            if n > 0 {
                hasher.update(&buf[..n]);
            }
        }
        hasher.update(&[u8::from(self.demo)]);
        hasher.update(&self.demo_tick.to_le_bytes());
        hasher.update(&[u8::from(self.mask_dirty)]);
        hasher.update(&self.last_world_w.to_le_bytes());
        hasher.update(&self.last_world_h.to_le_bytes());
        hasher.update(&self.solid);
        hash_le_i16(hasher, &self.vx);
        hash_le_i16(hasher, &self.vy);
        hash_le_i16(hasher, &self.press);
        hash_le_u16(hasher, &self.neutral);
        hash_le_u16(hasher, &self.miasma);
        hash_le_u16(hasher, &self.brine);
        hash_le_u16(hasher, &self.ether);
        hash_le_u16(hasher, &self.steam);
        hash_le_u16(hasher, &self.flame);
        hash_le_u16(hasher, &self.gust);
        hasher.update(&self.owner);
        hasher.update(&self.hot);
        hash_le_u16(hasher, &self.flam_x);
        hash_le_u16(hasher, &self.flam_y);
        let _ = postcard::serialize_with_flavor(&self.effects, super::Xxh3Flavor::new(hasher));
    }

    /// Injects a cloud of `species` centered at `(wx, wy)` with radius `rad_g` on the coarse grid.
    #[allow(clippy::too_many_arguments)]
    fn emit_species(
        &mut self,
        species: Vapor,
        wx: i32,
        wy: i32,
        world_w: u16,
        world_h: u16,
        rad_g: i32,
        amount: u16,
        (by, infusion): (u8, Infusion),
    ) {
        let (cx, cy) = Self::world_to_gas(wx, wy, world_w, world_h);
        let r = rad_g.clamp(1, i32::from(crate::enhancement::GAS_RADIUS));
        let r2 = r * r;
        let gw = i32::from(GAS_W);
        let gh = i32::from(GAS_H);
        let seat_by = if usize::from(by) < MAX_SEATS {
            by
        } else {
            NO_SEAT
        };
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
                self.add_species(i, species, fall, seat_by, infusion);
                match species {
                    Vapor::Neutral | Vapor::Burning | Vapor::Reactive(GasSpecies::Miasma) => {
                        self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + dx * 72);
                        self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + dy * 58);
                    }
                    Vapor::Reactive(GasSpecies::Brine) => {
                        self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + dx * 16);
                        self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + dy * 12 + 110);
                    }
                    Vapor::Reactive(GasSpecies::Ether) => {
                        self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + dx * 42);
                        self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + dy * 28 - 190);
                    }
                    Vapor::Reactive(GasSpecies::Steam) => {
                        let dist = isqrt(d2.max(1) * FX_ONE * FX_ONE);
                        self.vx[i] =
                            Self::clamp_vel(i32::from(self.vx[i]) + dx * FX_ONE * 380 / dist);
                        self.vy[i] =
                            Self::clamp_vel(i32::from(self.vy[i]) + dy * FX_ONE * 380 / dist - 55);
                    }
                }
            }
        }
    }

    fn add_species(&mut self, i: usize, species: Vapor, amount: i32, by: u8, infusion: Infusion) {
        let prev_dom = self.dominant_density(i);
        let target = match species {
            Vapor::Neutral => &mut self.neutral[i],
            Vapor::Burning => &mut self.flame[i],
            Vapor::Reactive(GasSpecies::Miasma) => &mut self.miasma[i],
            Vapor::Reactive(GasSpecies::Brine) => &mut self.brine[i],
            Vapor::Reactive(GasSpecies::Ether) => &mut self.ether[i],
            Vapor::Reactive(GasSpecies::Steam) => &mut self.steam[i],
        };
        let had = i32::from(*target);
        *target = Self::clamp_dens(had + amount);
        if species == Vapor::Reactive(GasSpecies::Brine) {
            self.effects.add_mist(i, infusion.element, amount, had);
        }
        if amount >= prev_dom / 2 {
            if by != NO_SEAT && species != Vapor::Neutral {
                self.owner[i] = by;
            }
            if infusion != Infusion::default() && self.effects.clouds.is_empty() {
                self.effects.clouds.resize(GAS_N, Infusion::default());
            }
            if let Some(c) = self.effects.clouds.get_mut(i) {
                *c = infusion;
            }
        }
    }

    #[inline]
    fn dominant_density(&self, i: usize) -> i32 {
        i32::from(
            self.miasma[i]
                .max(self.brine[i])
                .max(self.ether[i])
                .max(self.steam[i])
                .max(self.flame[i]),
        )
    }

    /// Feed a narrow core along the open world-space ray. Deposit one cross section per
    /// coarse step (at most 64 by 25 cells), never overlapping discs through the far wall.
    /// The slight alternating cross-current sheds a pair of eddies behind the advancing tip.
    pub(super) fn inject_gas_stream(
        &mut self,
        (species, amount, radius, size_pct, share): (Vapor, u16, u8, u16, u16),
        from: (i32, i32),
        to: (i32, i32),
        (dx, dy): (i32, i32),
        (by, infusion): (u8, Infusion),
        age: u16,
    ) {
        let (w, h) = (self.last_world_w, self.last_world_h);
        let (sx, sy) = Self::world_to_gas(from.0, from.1, w, h);
        let (ex, ey) = Self::world_to_gas(to.0, to.1, w, h);
        let (rx, ry) = (ex - sx, ey - sy);
        let steps = rx.abs().max(ry.abs());
        // Scale the basic nozzle *after* converting its width to this map's
        // grid. Scaling the burst radius first capped even a plain plume at
        // four cells in the practice cavern. Keep fractional outer rings so
        // one purchase changes coverage on both small and large maps.
        let basic = Self::scale_ref_radius(2, w).clamp(1, 4);
        let width_pct = (basic * i32::from(size_pct) * i32::from(share.max(1)))
            .clamp(100, i32::from(crate::enhancement::GAS_SIDE) * 100);
        let whole_radius = i32::from(radius) * i32::from(share.max(1));
        let legacy_width = Self::scale_ref_radius(whole_radius / 2, w).clamp(1, 4);
        let denom = steps.max(1);
        for step in 0..=steps {
            let cx = sx + rx * step / denom;
            let cy = sy + ry * step / denom;
            if self.solid[Self::idx(cx as usize, cy as usize)] != 0 {
                // Impact payloads can start on an open pixel in a majority-solid
                // floor tile. The pixel ray has already clipped the actual terrain.
                if step == 0 {
                    continue;
                }
                break;
            }
            let radius_pct = if share > 1 {
                // One ray's part of the whole cone, as wide for its length as ever.
                let whole = width_pct.max(legacy_width * 100);
                (step * whole / denom / i32::from(share)).min(step * 50)
            } else if size_pct <= 100 {
                (step * legacy_width / denom).min(step / 2) * 100
            } else {
                // Size widens the cone as well as the final cross-section.
                // A short nozzle or a wall must not silently erase investment.
                (step * width_pct / denom).min(step * i32::from(size_pct) / 2)
            };
            let r = (radius_pct + 99) / 100;
            let taper = 100 - 60 * step / denom;
            let pulse = (i32::from(age) - step).rem_euclid(16);
            let wobble = ((pulse - 8).abs() - 4) * 24;
            for sign in [-1, 1] {
                for offset in i32::from(sign > 0)..=r {
                    let side = sign * offset;
                    let gx = cx - ry * side / denom;
                    let gy = cy + rx * side / denom;
                    if !(1..i32::from(GAS_W) - 1).contains(&gx)
                        || !(1..i32::from(GAS_H) - 1).contains(&gy)
                    {
                        break;
                    }
                    let i = Self::idx(gx as usize, gy as usize);
                    if self.solid[i] != 0 {
                        break;
                    }
                    let weight = taper * (radius_pct + 100 - offset * 100) / (radius_pct + 100);
                    if weight == 0 {
                        continue;
                    }
                    let add = i32::from(amount) * weight / 240;
                    self.add_species(i, species, add, by, infusion);
                    let forward = 350 * weight / 100;
                    let lateral = wobble * weight / 100 + side * 32;
                    self.vx[i] = Self::clamp_vel(
                        i32::from(self.vx[i]) + (dx * forward - dy * lateral) / 16384,
                    );
                    self.vy[i] = Self::clamp_vel(
                        i32::from(self.vy[i]) + (dy * forward + dx * lateral) / 16384,
                    );
                    if species != Vapor::Neutral {
                        self.gust[i] = Self::clamp_dens(i32::from(self.gust[i]) + 9 * weight);
                    }
                }
            }
        }
    }

    /// Injects a directional jet (e.g. `Gust Wave`) into the gas field.
    #[allow(clippy::too_many_arguments)]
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

    /// Injects a radial wind/pressure burst. When `convert_only` is true (ordinary explosions,
    /// Opus S2), flame/steam are ONLY produced by igniting existing `miasma`/`ether` or boiling
    /// existing `brine`, never conjured out of thin air on unrelated explosions across the map.
    #[allow(clippy::too_many_arguments)]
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
        convert_only: bool,
    ) {
        let (cx, cy) = Self::world_to_gas(wx, wy, world_w, world_h);
        let gw = i32::from(GAS_W);
        let gh = i32::from(GAS_H);
        let r = rad_g.clamp(1, 10);
        let r2 = r * r;
        let seat_by = if usize::from(by) < MAX_SEATS {
            by
        } else {
            NO_SEAT
        };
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
                    // The square root must return Q8, so its input is Q16.
                    let dist = isqrt(d2 * FX_ONE * FX_ONE);
                    let push = strength * fall / 256;
                    self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + dx * FX_ONE * push / dist);
                    self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + dy * FX_ONE * push / dist);
                }
                let mut reacted = false;
                if flame_amt > 0 && d2 <= (r * r / 2).max(1) {
                    if !convert_only {
                        let add = i32::from(flame_amt) * fall / 256;
                        self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) + add);
                        reacted = true;
                    }
                    // Ignite overlapping fuel or flash-boil Brine!
                    if self.miasma[i] > 140 {
                        let m = i32::from(self.miasma[i]);
                        self.miasma[i] = 0;
                        self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) + m + 420);
                        reacted = true;
                    }
                    if self.ether[i] > 180 {
                        let e = i32::from(self.ether[i]);
                        self.ether[i] = 0;
                        self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) + e + 320);
                        self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + 300);
                        reacted = true;
                    }
                    if self.brine[i] > 240 {
                        let b = i32::from(self.brine[i]) / 2;
                        self.brine[i] = Self::clamp_dens(i32::from(self.brine[i]) - b);
                        self.steam[i] = Self::clamp_dens(i32::from(self.steam[i]) + b + 480);
                        reacted = true;
                    }
                }
                if steam_amt > 0 && !convert_only {
                    let add = i32::from(steam_amt) * fall / 256;
                    self.steam[i] = Self::clamp_dens(i32::from(self.steam[i]) + add);
                    reacted = true;
                }
                if gust_amt > 0 {
                    let add = i32::from(gust_amt) * fall / 256;
                    self.gust[i] = Self::clamp_dens(i32::from(self.gust[i]) + add);
                }
                if reacted && seat_by != NO_SEAT {
                    self.owner[i] = seat_by;
                }
            }
        }
    }

    /// Freezes buoyant `Ether` / `Steam` near `(wx, wy)` and returns world positions to seed `Snow`.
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

    /// Four-species showcase loop for `--gas-demo` (local preview only; rejected in `restore`).
    fn step_demo(&mut self, world_w: u16, world_h: u16) {
        if !self.demo {
            return;
        }
        let t = self.demo_tick % 240;
        self.demo_tick = self.demo_tick.wrapping_add(1);
        if t < 65 {
            self.emit_species(
                Vapor::Reactive(GasSpecies::Brine),
                148,
                178,
                world_w,
                world_h,
                2,
                1250,
                (NO_SEAT, Infusion::default()),
            );
            self.emit_species(
                Vapor::Reactive(GasSpecies::Ether),
                196,
                144,
                world_w,
                world_h,
                2,
                1300,
                (NO_SEAT, Infusion::default()),
            );
        }
        if t < 42 {
            self.inject_gas_stream(
                (Vapor::Reactive(GasSpecies::Miasma), GAS_DENS_MAX, 5, 100, 1),
                (384, 186),
                (384 - ((t as i32 + 1) * 10).min(103), 186),
                (-16384, 0),
                (NO_SEAT, Infusion::default()),
                t as u16,
            );
        }
        if t == 58 {
            self.inject_radial(
                304, 184, world_w, world_h, 3, 380, 3000, 0, 700, NO_SEAT, true,
            );
        }
        if (24..110).contains(&t) {
            self.inject_jet(120, 120, world_w, world_h, 16384, -400, 10, 3, 440, 1800);
        }
        if (92..108).contains(&t) {
            self.emit_species(
                Vapor::Reactive(GasSpecies::Steam),
                256,
                170,
                world_w,
                world_h,
                2,
                1500,
                (NO_SEAT, Infusion::default()),
            );
        }
        if (114..126).contains(&t) {
            self.inject_radial(
                320, 128, world_w, world_h, 3, 520, 3800, 0, 1100, NO_SEAT, false,
            );
            self.inject_radial(
                256, 56, world_w, world_h, 2, 340, 2600, 0, 800, NO_SEAT, false,
            );
        }
    }

    /// Advances one deterministic, mirror-symmetric integer fluid tick (Opus B1, S4, S7).
    pub fn step(
        &mut self,
        world_w: u16,
        world_h: u16,
        rules: &FieldReactions,
    ) -> (bool, Vec<(i32, i32)>) {
        // Resolve once per tick. The same reaction applies to a hot pixel
        // sample and to a neighboring flame front.
        let fuel = rules.above(VaporChannel::Fuel, ReactionVerb::Ignite);
        let buoyant = rules.above(VaporChannel::Buoyant, ReactionVerb::Ignite);
        let heavy = rules.above(VaporChannel::Heavy, ReactionVerb::Heat);
        self.ensure_scratch();
        self.step_demo(world_w, world_h);

        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);

        self.sync_walls();
        // Anywhere the last tick left gas, or wind that has to slow down.
        let gas = self.gas_rows();
        if !self.demo && gas.iter().flatten().all(|&row| visit(row, u64::MAX) == 0) {
            return (self.settle(), Vec::new());
        }
        let flames = gas[Self::FLAME];
        let mut busy = moving(&self.vx, &self.vy);
        for channel in &gas[..Self::GUST] {
            busy = union(&busy, channel);
        }

        // Snapshot flames so a newly lit neighbour cannot propagate until the next tick.
        self.d2_tmp.copy_from_slice(&self.flame);
        self.vx_tmp.fill(0);
        self.vy_tmp.fill(0);

        let mut ignites = Vec::new();
        for (gy, &busy) in busy.iter().enumerate() {
            let mut cells = visit(busy, self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let m = i32::from(self.miasma[i]);
                let b = i32::from(self.brine[i]);
                let e = i32::from(self.ether[i]);
                let s = i32::from(self.steam[i]);
                let f = i32::from(self.d2_tmp[i]);

                // Hot CA cells (Fire, Lava, BURNING) ignite overlapping gas (Opus S4).
                if self.hot[i] != 0 {
                    if m > i32::from(fuel) {
                        let burn = (m * 4 / 5).max(220);
                        self.miasma[i] = Self::clamp_dens(i32::from(self.miasma[i]) - burn);
                        self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) + burn + 720);
                    }
                    if e > i32::from(buoyant) {
                        let burn = (e * 3 / 4).max(220);
                        self.ether[i] = Self::clamp_dens(i32::from(self.ether[i]) - burn);
                        self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) + burn + 600);
                        self.vy_tmp[i] = Self::clamp_vel(i32::from(self.vy_tmp[i]) + 460);
                    }
                    if b > i32::from(heavy) {
                        let boil = (b * 2 / 3).max(220);
                        self.brine[i] = Self::clamp_dens(i32::from(self.brine[i]) - boil);
                        self.steam[i] = Self::clamp_dens(i32::from(self.steam[i]) + boil + 560);
                    }
                }

                // Low drag so swirling billows travel down corridors & wrap around pillars.
                let vx = i32::from(self.vx[i]) * 251 / 256;
                let mut vy = i32::from(self.vy[i]) * 251 / 256;
                vy += (m * 20 + b * 86 - e * 135 - s * 48 - f * 185) / i32::from(GAS_DENS_MAX);
                self.vx[i] = Self::clamp_vel(vx);
                self.vy[i] = Self::clamp_vel(vy);

                // Symmetric radial expansion push accumulated in vx_tmp/vy_tmp so clouds surge & billow.
                let inert = i32::from(self.neutral[i]);
                if m > 220 || s > 260 || b > 320 || e > 320 || inert > 220 {
                    let push = m / 10 + s / 5 + b / 48 + e / 22 + inert / 10;
                    if push > 0 {
                        if self.solid[i - 1] == 0 {
                            self.vx_tmp[i - 1] =
                                Self::clamp_vel(i32::from(self.vx_tmp[i - 1]) - push);
                        }
                        if self.solid[i + 1] == 0 {
                            self.vx_tmp[i + 1] =
                                Self::clamp_vel(i32::from(self.vx_tmp[i + 1]) + push);
                        }
                        if self.solid[i - gw] == 0 {
                            self.vy_tmp[i - gw] =
                                Self::clamp_vel(i32::from(self.vy_tmp[i - gw]) - push);
                        }
                        if self.solid[i + gw] == 0 {
                            self.vy_tmp[i + gw] =
                                Self::clamp_vel(i32::from(self.vy_tmp[i + gw]) + push);
                        }
                    }
                }
            }
        }
        // Finish all buoyancy and pressure sources before consuming neighbouring
        // fuel. Otherwise the later side of a flame wave expands less than the first.
        self.o_tmp.copy_from_slice(&self.owner);
        for (gy, &flames) in flames.iter().enumerate().take(gh - 1).skip(1) {
            let mut cells = visit(flames, INNER);
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let f = self.d2_tmp[i];
                if f > rules.flame_above {
                    // Use the recorded flammable pixel inside this cell (Opus S4).
                    if ignites.len() < MAX_CA_IGNITES_PER_TICK
                        && f > rules.ignite_above
                        && self.flam_x[i] != u16::MAX
                    {
                        ignites.push((i32::from(self.flam_x[i]), i32::from(self.flam_y[i])));
                    }
                    let src_owner = self.o_tmp[i];
                    for (ni, dx, dy) in [
                        (i - 1, -1i32, 0i32),
                        (i + 1, 1, 0),
                        (i - gw, 0, -1),
                        (i + gw, 0, 1),
                    ] {
                        if self.solid[ni] != 0 {
                            continue;
                        }
                        if self.miasma[ni] > fuel {
                            let burn = (i32::from(self.miasma[ni]) * 4 / 5).max(220);
                            self.miasma[ni] = Self::clamp_dens(i32::from(self.miasma[ni]) - burn);
                            self.flame[ni] =
                                Self::clamp_dens(i32::from(self.flame[ni]) + burn + 720);
                            self.vx_tmp[ni] =
                                Self::clamp_vel(i32::from(self.vx_tmp[ni]) + dx * 420);
                            self.vy_tmp[ni] =
                                Self::clamp_vel(i32::from(self.vy_tmp[ni]) + dy * 420 - 110);
                            if src_owner != NO_SEAT {
                                self.owner[ni] = src_owner;
                            }
                        } else if self.ether[ni] > buoyant {
                            let burn = (i32::from(self.ether[ni]) * 3 / 4).max(220);
                            self.ether[ni] = Self::clamp_dens(i32::from(self.ether[ni]) - burn);
                            self.flame[ni] =
                                Self::clamp_dens(i32::from(self.flame[ni]) + burn + 600);
                            self.vx_tmp[ni] =
                                Self::clamp_vel(i32::from(self.vx_tmp[ni]) + dx * 300);
                            self.vy_tmp[ni] = Self::clamp_vel(i32::from(self.vy_tmp[ni]) + 520);
                            if src_owner != NO_SEAT {
                                self.owner[ni] = src_owner;
                            }
                        } else if self.brine[ni] > heavy {
                            let boil = (i32::from(self.brine[ni]) * 2 / 3).max(220);
                            self.brine[ni] = Self::clamp_dens(i32::from(self.brine[ni]) - boil);
                            self.steam[ni] =
                                Self::clamp_dens(i32::from(self.steam[ni]) + boil + 560);
                            self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) - 180);
                            self.vy_tmp[ni] = Self::clamp_vel(i32::from(self.vy_tmp[ni]) - 220);
                            if src_owner != NO_SEAT {
                                self.owner[ni] = src_owner;
                            }
                        }
                    }
                }
            }
        }
        // Apply accumulated symmetric impulses.
        let pushed = moving(&self.vx_tmp, &self.vy_tmp);
        for (gy, &pushed) in pushed.iter().enumerate() {
            let mut cells = visit(pushed, self.flow.air[gy]);
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + i32::from(self.vx_tmp[i]));
                self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + i32::from(self.vy_tmp[i]));
            }
        }

        // 2. Vorticity confinement. Still air has no curl, and no curl is no force.
        // `wind` holds at least every cell that can be moving, here and below.
        let wind = union(&busy, &pushed);
        let mut curls = [0; rows::H];
        self.curl.fill(0);
        for (gy, curls) in curls.iter_mut().enumerate().take(gh - 1).skip(1) {
            let mut cells = visit(near(&wind, gy), self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let dv_y = i32::from(self.vy[i + 1]) - i32::from(self.vy[i - 1]);
                let du_y = i32::from(self.vx[i + gw]) - i32::from(self.vx[i - gw]);
                self.curl[i] = (dv_y - du_y) >> 1;
                *curls |= u64::from(self.curl[i] != 0) << gx;
            }
        }
        for (gy, &curls) in curls.iter().enumerate().take(gh - 2).skip(2) {
            let mut cells = visit(curls, self.flow.open(gy)) & (INNER << 1 & INNER >> 1);
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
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

        // 3. Projection + velocity advection + re-projection.
        let wind = self.project(&union(&wind, &curls));
        self.advect_vel(&wind);
        core::mem::swap(&mut self.vx, &mut self.vx_tmp);
        core::mem::swap(&mut self.vy, &mut self.vy_tmp);
        let wind = self.project(&wind);

        self.turn_corners(&wind);

        // 4. Advect owner ONCE from dominant species (Opus S7), then advect each species, only
        // where the wind can carry some.
        let reach = self.reach();
        let gas = self.gas_rows().map(|channel| spread(&channel, reach));
        let clouds = gas[..Self::GUST]
            .iter()
            .fold([0; rows::H], |all, channel| union(&all, channel));
        self.fill_back_cache(&union(&clouds, &gas[Self::GUST]));
        self.advect_owner_dominant(&clouds);
        // The scalar loops only overwrite interior cells. Clear the shared
        // scratch before the first swap so its border matches a fresh restore.
        self.d_tmp.fill(0);
        let [neutral, miasma, brine, ether, steam, flame, gust] = &gas;
        self.advect_vapor(false, miasma);
        if neutral.iter().any(|&row| row != 0) {
            self.advect_vapor(true, neutral);
        }
        self.advect_scalar_brine(brine);
        self.advect_scalar_ether(ether);
        self.advect_scalar_steam(steam);
        self.advect_scalar_flame(flame);
        self.advect_scalar_gust(gust);
        self.back_valid = false;

        // 5. Sleep check.
        let thick = |channel: &Vec<u16>| channel.iter().any(|&d| d >= SLEEP_DENS);
        if self.channels().into_iter().any(thick) {
            return (true, ignites);
        }
        let mut max_d = 0u16;
        let mut max_v = 0i32;
        for i in 0..GAS_N {
            let d = self.miasma[i]
                .max(self.neutral[i])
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
        if !self.demo && max_d == 0 {
            // Clear lingering residual velocity/pressure so the field sleeps promptly once
            // all visible gas and gust densities have decayed to zero.
            self.still();
            return (false, ignites);
        }
        let still_active = self.demo || max_v >= SLEEP_VEL;
        (still_active, ignites)
    }

    /// The gas channels, in the order the constants below index.
    fn channels(&self) -> [&Vec<u16>; 7] {
        [
            &self.neutral,
            &self.miasma,
            &self.brine,
            &self.ether,
            &self.steam,
            &self.flame,
            &self.gust,
        ]
    }
    const FLAME: usize = 5;
    const GUST: usize = 6;

    /// The cells holding each channel.
    fn gas_rows(&self) -> [Rows; 7] {
        self.channels().map(|channel| nonzero(channel))
    }

    fn still(&mut self) {
        self.vx.fill(0);
        self.vy.fill(0);
        self.press.fill(0);
        // A precaution without a test: no run found so far differs without it. What `flow` knows
        // describes the pressure just erased, so the next tick computes it all again.
        self.flow.valid = false;
    }

    /// A whole tick of a field without gas or gust: the wind left in it dies at once, and marks
    /// left by old clouds go. An anchored spell keeps such a field awake. Returns false: asleep.
    fn settle(&mut self) -> bool {
        self.advect_owner_dominant(&[0; rows::H]);
        self.d_tmp.fill(0);
        self.d2_tmp.fill(0);
        self.still();
        false
    }

    /// How many cells away the wind can carry anything this tick, at least the next cell.
    fn reach(&self) -> usize {
        let fastest = |v: &[i16]| v.iter().fold(0, |m, &v| v.unsigned_abs().max(m));
        usize::from(fastest(&self.vx).max(fastest(&self.vy)) >> 8) + 1
    }

    /// Notices walls that came or went since the last projection, and recomputes everything then.
    fn sync_walls(&mut self) {
        let air = rows::zero_bytes(&self.solid);
        let known = self.flow.valid && self.flow.air == air;
        #[cfg(test)]
        let known = known && !rows::VISIT_ALL.with(core::cell::Cell::get);
        if known {
            return;
        }
        self.flow = Flow {
            valid: true,
            air,
            ..Flow::default()
        };
        self.div.fill(0);
        for (gy, air) in air.into_iter().enumerate().take(rows::H - 1).skip(1) {
            self.flow.stale[gy] = self.flow.open(gy);
            self.flow.slope[gy] = self.flow.open(gy);
            let mut walls = !air & INNER;
            while let Some(gx) = pop(&mut walls) {
                self.press[Self::idx(gx, gy)] = 0;
            }
        }
    }

    // At a convex corner the five-point pressure stencil cannot see the flow on the
    // other face. Carry tangential momentum round the lip through the open diagonal.
    fn turn_corners(&mut self, wind: &Rows) {
        self.vx_tmp.copy_from_slice(&self.vx);
        self.vy_tmp.copy_from_slice(&self.vy);
        let gw = usize::from(GAS_W);
        // Only a wall with moving air beside it has a lip to turn round.
        for gy in 2..usize::from(GAS_H) - 2 {
            let walls = !self.flow.air[gy] & (INNER << 1 & INNER >> 1);
            let mut cells = visit(near(wind, gy), walls);
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                for (a, sx) in [(i - 1, 1), (i + 1, -1)] {
                    if self.solid[a] != 0 {
                        continue;
                    }
                    for (b, corner, sy) in [(i - gw, a - gw, 1), (i + gw, a + gw, -1)] {
                        if self.solid[b] != 0 || self.solid[corner] != 0 {
                            continue;
                        }
                        let along_y = (-sy * i32::from(self.vy_tmp[a])).clamp(0, FX_ONE);
                        let along_x = (-sx * i32::from(self.vx_tmp[b])).clamp(0, FX_ONE);
                        if along_y > along_x {
                            self.vy[corner] = Self::clamp_vel(-sy * along_y);
                            self.vx[corner] = 0;
                            self.vx[b] = Self::clamp_vel(sx * along_y);
                        } else if along_x > along_y {
                            self.vx[corner] = Self::clamp_vel(-sx * along_x);
                            self.vy[corner] = 0;
                            self.vy[a] = Self::clamp_vel(sy * along_x);
                        }
                    }
                }
            }
        }
    }

    /// Red-black pressure solve and its push on the wind. A cell is evaluated again only when its
    /// divergence or a neighbour's pressure changed since its last evaluation: the same inputs
    /// give the same pressure. That holds from one call to the next, so still air costs nothing.
    /// `wind` holds every cell that may be moving. Returns the inner cells moving afterwards.
    fn project(&mut self, wind: &Rows) -> Rows {
        let Self {
            vx,
            vy,
            div,
            press,
            flow,
            ..
        } = self;
        let (vx, vy) = (grid_mut(vx), grid_mut(vy));
        let (div, press) = (grid_mut(div), grid_mut(press));
        // Set where the cell beside column `x` is air.
        let beside = |air: &Rows, y: usize| (air[y] << 1, air[y] >> 1, air[y - 1], air[y + 1]);
        let has = |bits: u64, x: usize| bits >> (x & 63) & 1 != 0;

        for y in 1..rows::H - 1 {
            let (l, r, u, d) = beside(&flow.air, y);
            let open = flow.open(y);
            let mut cells = visit(near(wind, y) | flow.div[y], open);
            while let Some(x) = pop(&mut cells) {
                let at = |air: u64, v: i16| if has(air, x) { i32::from(v) } else { 0 };
                let across = at(r, vx[y][(x + 1) & 63]) - at(l, vx[y][(x - 1) & 63]);
                let down = at(d, vy[y + 1][x & 63]) - at(u, vy[y - 1][x & 63]);
                // Four speeds of at most MAX_VEL, halved.
                let new = (-(across + down) >> 1) as i16;
                let old = &mut div[y][x & 63];
                if *old != new {
                    *old = new;
                    flow.stale[y] |= 1 << x;
                    flow.div[y] = flow.div[y] & !(1 << x) | u64::from(new != 0) << x;
                }
            }
        }

        let mut touched = [0; rows::H];
        for color in 0..2 * GS_ITERS {
            for y in 1..rows::H - 1 {
                // Columns with (x + y + color) odd.
                let half = 0xAAAA_AAAA_AAAA_AAAA_u64 >> ((y + color) & 1);
                let open = flow.open(y) & half;
                let mut cells = visit(flow.stale[y], open);
                if cells == 0 {
                    continue;
                }
                flow.stale[y] &= !cells;
                let (l, r, u, d) = beside(&flow.air, y);
                let clear = l & r & u & d;
                let mut changed = 0u64;
                let mut beside_wall = cells & !clear;
                cells &= clear;
                let mut store = |old: &mut i16, x: usize, p: i32| {
                    let p = p.clamp(-MAX_PRESS, MAX_PRESS) as i16;
                    changed |= u64::from(*old != p) << x;
                    *old = p;
                };
                while let Some(x) = pop(&mut cells) {
                    let sum = i32::from(div[y][x & 63])
                        + i32::from(press[y][(x - 1) & 63])
                        + i32::from(press[y][(x + 1) & 63])
                        + i32::from(press[y - 1][x & 63])
                        + i32::from(press[y + 1][x & 63]);
                    store(&mut press[y][x & 63], x, sum >> 2);
                }
                while let Some(x) = pop(&mut beside_wall) {
                    let mut sum = i32::from(div[y][x & 63]);
                    let mut count = 0;
                    for (p, air) in [
                        (press[y][(x - 1) & 63], l),
                        (press[y][(x + 1) & 63], r),
                        (press[y - 1][x & 63], u),
                        (press[y + 1][x & 63], d),
                    ] {
                        if has(air, x) {
                            sum += i32::from(p);
                            count += 1;
                        }
                    }
                    store(
                        &mut press[y][x & 63],
                        x,
                        if count > 0 { sum / count } else { 0 },
                    );
                }
                flow.stale[y] |= changed << 1 | changed >> 1;
                flow.stale[y - 1] |= changed;
                flow.stale[y + 1] |= changed;
                touched[y] |= changed;
            }
        }

        let mut moving = [0; rows::H];
        for y in 1..rows::H - 1 {
            let (l, r, u, d) = beside(&flow.air, y);
            let open = flow.open(y);
            let mut walls = wind[y] & INNER & !open;
            while let Some(x) = pop(&mut walls) {
                vx[y][x & 63] = 0;
                vy[y][x & 63] = 0;
            }
            let mut cells = visit(wind[y] | flow.slope[y] | near(&touched, y), open);
            while let Some(x) = pop(&mut cells) {
                let here = press[y][x & 63];
                let at = |air: u64, p: i16| i32::from(if has(air, x) { p } else { here });
                let across = (at(r, press[y][(x + 1) & 63]) - at(l, press[y][(x - 1) & 63])) >> 1;
                let down = (at(d, press[y + 1][x & 63]) - at(u, press[y - 1][x & 63])) >> 1;
                flow.slope[y] = flow.slope[y] & !(1 << x) | u64::from(across | down != 0) << x;
                // No through-flow at a face. Preserve the tangential component so that
                // a jet hitting a pillar splits and runs along its sides.
                let face = |v: i32, before: u64, after: u64| {
                    if (v < 0 && !has(before, x)) || (v > 0 && !has(after, x)) {
                        0
                    } else {
                        Self::clamp_vel(v)
                    }
                };
                let to_x = face(i32::from(vx[y][x & 63]) - across, l, r);
                let to_y = face(i32::from(vy[y][x & 63]) - down, u, d);
                vx[y][x & 63] = to_x;
                vy[y][x & 63] = to_y;
                moving[y] |= u64::from(to_x | to_y != 0) << x;
            }
        }
        moving
    }

    /// Fills `back` for the scalar advection passes that follow (`step` only).
    fn fill_back_cache(&mut self, reached: &Rows) {
        for (gy, &reached) in reached.iter().enumerate() {
            let mut cells = visit(reached, self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let (x0, y0, fx, fy) = self.sample_back_cell(gx, gy);
                // x0 < GAS_W, y0 < GAS_H, fx and fy in 0..256.
                self.back[Self::idx(gx, gy)] = [x0 as u8, y0 as u8, fx as u8, fy as u8];
            }
        }
        self.back_valid = true;
    }

    /// [`Self::sample_back_cell`] of the open interior cell `(gx, gy)` (index `i`), from `back`
    /// while it is valid.
    #[inline]
    fn back_at(&self, gx: usize, gy: usize, i: usize) -> (usize, usize, i32, i32) {
        if !self.back_valid {
            return self.sample_back_cell(gx, gy);
        }
        let [x0, y0, fx, fy] = self.back[i];
        let cached = (
            usize::from(x0),
            usize::from(y0),
            i32::from(fx),
            i32::from(fy),
        );
        debug_assert_eq!(cached, self.sample_back_cell(gx, gy));
        cached
    }

    #[inline]
    fn sample_back_cell(&self, gx: usize, gy: usize) -> (usize, usize, i32, i32) {
        let i = Self::idx(gx, gy);
        let (max_x, max_y) = (BACK_MAX_X, BACK_MAX_Y);
        // A fast backtrace can cross up to four cells. Keep the local value if a wall
        // lies between this cell and the source, even when the source itself is open.
        let vx = i32::from(self.vx[i]);
        let vy = i32::from(self.vy[i]);
        let steps = vx.abs().max(vy.abs()) / FX_ONE;
        for k in 1..=steps {
            let x = (gx as i32 - (vx * k / (steps + 1) + 128).div_euclid(FX_ONE))
                .clamp(0, i32::from(GAS_W) - 1);
            let y = (gy as i32 - (vy * k / (steps + 1) + 128).div_euclid(FX_ONE))
                .clamp(0, i32::from(GAS_H) - 1);
            if self.solid[Self::idx(x as usize, y as usize)] != 0 {
                return (gx, gy, 0, 0);
            }
        }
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

    /// A cell at rest traces back to itself, so it stays at rest.
    fn advect_vel(&mut self, wind: &Rows) {
        Self::clear_inner(&mut self.vx_tmp);
        Self::clear_inner(&mut self.vy_tmp);
        for (gy, &wind) in wind.iter().enumerate() {
            let mut cells = visit(wind, self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let (x0, y0, fx, fy) = self.sample_back_cell(gx, gy);
                let nvx = Self::bilerp_i16(&self.vx, &self.solid, x0, y0, fx, fy, 0);
                let nvy = Self::bilerp_i16(&self.vy, &self.solid, x0, y0, fx, fy, 0);
                self.vx_tmp[i] = Self::clamp_vel(nvx);
                self.vy_tmp[i] = Self::clamp_vel(nvy);
            }
        }
    }

    /// `reached` holds every cell that a cloud is in or can enter this tick.
    fn advect_owner_dominant(&mut self, reached: &Rows) {
        self.o_tmp.copy_from_slice(&self.owner);
        self.cloud_tmp.clone_from(&self.effects.clouds);
        for (gy, &reached) in reached.iter().enumerate().take(rows::H - 1).skip(1) {
            let open = self.flow.open(gy);
            let mut walls = INNER & !open;
            while let Some(gx) = pop(&mut walls) {
                let i = Self::idx(gx, gy);
                if let Some(c) = self.cloud_tmp.get_mut(i) {
                    *c = Infusion::default();
                }
                self.o_tmp[i] = NO_SEAT;
            }
            let mut cells = visit(reached, open);
            // No gas here and none arriving: a cloud's mark goes unless it is held.
            if !self.cloud_tmp.is_empty() {
                let mut bare = open & !cells;
                while let Some(gx) = pop(&mut bare) {
                    let c = &mut self.cloud_tmp[Self::idx(gx, gy)];
                    if !c.held() {
                        *c = Infusion::default();
                    }
                }
            }
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let (x0, y0, _fx, _fy) = self.back_at(gx, gy, i);
                let src = Self::idx(x0, y0);
                self.advect_infusion(i, src);
                if self.solid[src] == 0
                    && self.owner[src] != NO_SEAT
                    && self.dominant_density(src) > self.dominant_density(i)
                {
                    self.o_tmp[i] = self.owner[src];
                }
            }
        }
        core::mem::swap(&mut self.owner, &mut self.o_tmp);
        core::mem::swap(&mut self.effects.clouds, &mut self.cloud_tmp);
    }

    /// Zeroes the interior of a scratch field. Its outer ring moves through the swaps as it is.
    fn clear_inner<T: Copy + Default>(tmp: &mut [T]) {
        for row in &mut grid_mut(tmp)[1..rows::H - 1] {
            row[1..usize::from(GAS_W) - 1].fill(T::default());
        }
    }

    /// Neutral vapor and Miasma share transport and diffusion only. `reached`, here and in the
    /// passes below, holds every cell the channel is in or can enter this tick.
    fn advect_vapor(&mut self, neutral: bool, reached: &Rows) {
        let field = if neutral { &self.neutral } else { &self.miasma };
        let gw = usize::from(GAS_W);
        Self::clear_inner(&mut self.d_tmp);
        for (gy, &reached) in reached.iter().enumerate() {
            let mut cells = visit(reached, self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let (x0, y0, fx, fy) = self.back_at(gx, gy, i);
                let fb = i32::from(field[i]);
                let adv = Self::bilerp_u16(field, &self.solid, x0, y0, fx, fy, fb);
                let lap = i32::from(field[i - 1])
                    + i32::from(field[i + 1])
                    + i32::from(field[i - gw])
                    + i32::from(field[i + gw])
                    - 4 * fb;
                let next = (adv + (lap >> 6)) * 255 / 256;
                self.d_tmp[i] = Self::clamp_dens(next - 1);
            }
        }
        let target = if neutral {
            &mut self.neutral
        } else {
            &mut self.miasma
        };
        core::mem::swap(target, &mut self.d_tmp);
    }

    /// What the mist in cell `i` is made of after it flowed in from round `(x0, y0)`: the same parts that make up
    /// its new density. A source that is kept going keeps its element.
    fn mist_after(&self, i: usize, (x0, y0): (usize, usize), (fx, fy): (i32, i32)) -> MatId {
        let mists = &self.effects.mists;
        let own = mists[i];
        let source = |c: &Infusion| c.held() && c.is_mist();
        if self.effects.clouds.get(i).is_some_and(source) {
            return own;
        }
        let gw = usize::from(GAS_W);
        let near = Self::idx(x0, y0);
        let mut stays = 256 * 256;
        let part = |(k, share): (usize, i32)| {
            if self.solid[k] != 0 {
                // A wall gives back what was here.
                stays += 3 * share;
                (own, 0)
            } else {
                (mists[k], 3 * share * i32::from(self.brine[k]))
            }
        };
        let [a, b, c, d] = [
            (near, (256 - fx) * (256 - fy)),
            (near + 1, fx * (256 - fy)),
            (near + gw, (256 - fx) * fy),
            (near + gw + 1, fx * fy),
        ]
        .map(part);
        most_of(own, [(own, stays * i32::from(self.brine[i])), a, b, c, d])
    }

    fn advect_scalar_brine(&mut self, reached: &Rows) {
        Self::clear_inner(&mut self.d_tmp);
        let named = !self.effects.mists.is_empty();
        self.mist_tmp.clear();
        self.mist_tmp.resize(self.effects.mists.len(), MatId::AIR);
        for (gy, &reached) in reached.iter().enumerate() {
            let mut cells = visit(reached, self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let (x0, y0, fx, fy) = self.back_at(gx, gy, i);
                let fb = i32::from(self.brine[i]);
                let adv = Self::bilerp_u16(&self.brine, &self.solid, x0, y0, fx, fy, fb);
                // Heavy mist leaves a wet wake instead of evacuating the pool on impact.
                let next = (3 * adv + fb) * 511 / 2048;
                self.d_tmp[i] = Self::clamp_dens(next - 1);
                if named && self.d_tmp[i] > 0 {
                    self.mist_tmp[i] = self.mist_after(i, (x0, y0), (fx, fy));
                }
            }
        }
        core::mem::swap(&mut self.brine, &mut self.d_tmp);
        core::mem::swap(&mut self.effects.mists, &mut self.mist_tmp);
    }

    fn advect_scalar_ether(&mut self, reached: &Rows) {
        let gw = usize::from(GAS_W);
        Self::clear_inner(&mut self.d_tmp);
        for (gy, &reached) in reached.iter().enumerate() {
            let mut cells = visit(reached, self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let (x0, y0, fx, fy) = self.back_at(gx, gy, i);
                let fb = i32::from(self.ether[i]);
                let adv = Self::bilerp_u16(&self.ether, &self.solid, x0, y0, fx, fy, fb);
                let lap = i32::from(self.ether[i - 1])
                    + i32::from(self.ether[i + 1])
                    + i32::from(self.ether[i - gw])
                    + i32::from(self.ether[i + gw])
                    - 4 * fb;
                let next = (adv + (lap >> 7)) * 255 / 256;
                self.d_tmp[i] = Self::clamp_dens(next - 1);
            }
        }
        core::mem::swap(&mut self.ether, &mut self.d_tmp);
    }

    fn advect_scalar_steam(&mut self, reached: &Rows) {
        let gw = usize::from(GAS_W);
        Self::clear_inner(&mut self.d_tmp);
        for (gy, &reached) in reached.iter().enumerate() {
            let mut cells = visit(reached, self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let (x0, y0, fx, fy) = self.back_at(gx, gy, i);
                let fb = i32::from(self.steam[i]);
                let adv = Self::bilerp_u16(&self.steam, &self.solid, x0, y0, fx, fy, fb);
                let lap = i32::from(self.steam[i - 1])
                    + i32::from(self.steam[i + 1])
                    + i32::from(self.steam[i - gw])
                    + i32::from(self.steam[i + gw])
                    - 4 * fb;
                // Retain some hot vapor as the pressure wave outruns its source.
                let next = ((adv * 3 + fb) / 4 + (lap >> 6)) * 254 / 256;
                self.d_tmp[i] = Self::clamp_dens(next - 2);
            }
        }
        core::mem::swap(&mut self.steam, &mut self.d_tmp);
    }

    fn advect_scalar_flame(&mut self, reached: &Rows) {
        Self::clear_inner(&mut self.d2_tmp);
        for (gy, &reached) in reached.iter().enumerate() {
            let mut cells = visit(reached, self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let (x0, y0, fx, fy) = self.back_at(gx, gy, i);
                let fb = i32::from(self.flame[i]);
                let adv = Self::bilerp_u16(&self.flame, &self.solid, x0, y0, fx, fy, fb);
                // Burning gas leaves a luminous wake as hot smoke rises.
                let next = (adv * 3 + fb) * 250 / 1024;
                self.d2_tmp[i] = Self::clamp_dens(next - 10);
            }
        }
        core::mem::swap(&mut self.flame, &mut self.d2_tmp);
    }

    fn advect_scalar_gust(&mut self, reached: &Rows) {
        Self::clear_inner(&mut self.d2_tmp);
        for (gy, &reached) in reached.iter().enumerate() {
            let mut cells = visit(reached, self.flow.open(gy));
            while let Some(gx) = pop(&mut cells) {
                let i = Self::idx(gx, gy);
                let (x0, y0, fx, fy) = self.back_at(gx, gy, i);
                let fb = i32::from(self.gust[i]);
                let adv = Self::bilerp_u16(&self.gust, &self.solid, x0, y0, fx, fy, fb);
                let next = adv * 246 / 256;
                self.d2_tmp[i] = Self::clamp_dens(next - 7);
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

impl Sim {
    /// Measurement branch only. Same hurt mask as the contact pass at a sample position.
    /// Bit n means damaging gas of DamageKind n attributed to the specified owner.
    pub fn trace_cloud(&self, owner: u8, at: crate::Px) -> u8 {
        let Some(mut a) = self.state.artificers.first().copied() else { return 0 };
        a.alive=true;
        a.hp=1;
        a.x=(at.x-i32::from(crate::ARTIFICER_W)/2)<<8;
        a.y=(at.y-i32::from(crate::ARTIFICER_H)/2)<<8;
        let mut mask=0;
        for h in self.cloud_harm(&a).into_iter().flatten() {
            if h.by==Some(SeatId(owner)){mask|=1 << (h.kind as u8);}
        }
        mask
    }

    /// The three samples used to check whether a bolt is worth trying.
    pub fn trace_mist(&self, at: crate::Px) -> bool {
        let Some(g)=self.state.gas.as_ref() else {return false};
        [-7,0,6].into_iter().any(|dy|g.sample_world(at.x,at.y+dy,self.state.w,self.state.h).3>=350)
    }

    /// Caster, slot and origin of each gas stream starting in this step.
    pub fn trace_streams(&self, streams:&mut Vec<(u8,u8,crate::Px)>) {
        streams.clear();
        for b in &self.state.bodies {
            if b.age==1 && b.node.gas_emit.is_some() && matches!(b.mode,super::spell::Mode::Brush{..}) {
                streams.push((b.owner,b.slot,crate::Px{x:i32::from(b.ox),y:i32::from(b.oy)}));
            }
        }
    }

    /// Returns a read-only snapshot of the active gas fluid field, or `None` when idle.
    pub fn gas_snapshot(&self) -> Option<GasSnapshot> {
        self.state.gas.as_ref().map(|g| g.snapshot(self.state.tick))
    }

    /// Enables or disables the four-species gas showcase loop (used by local `--gas-demo` only).
    pub fn set_gas_demo(&mut self, on: bool) {
        if on {
            let g = self.ensure_gas();
            g.demo = true;
            g.demo_tick = 0;
        } else if let Some(g) = self.state.gas.as_mut() {
            g.demo = false;
            g.demo_tick = 0;
        }
    }

    fn lava_mat_id(&self) -> MatId {
        self.tables
            .materials
            .iter()
            .position(|m| m.name == "Lava")
            .and_then(|i| u8::try_from(i).ok())
            .map_or(MatId::AIR, MatId)
    }

    /// Lazily allocates `State::gas` and refreshes its obstacle mask if needed.
    pub(super) fn ensure_gas(&mut self) -> &mut GasField {
        let (w, h) = (self.state.w, self.state.h);
        // A new field syncs once (it is not `mask_synced`, so fully); an existing one when dirty.
        let fresh = self.state.gas.is_none();
        let g = self.state.gas.get_or_insert_with(GasField::new);
        if fresh || g.mask_dirty || g.last_world_w != w || g.last_world_h != h {
            self.sync_gas_mask();
        }
        self.state.gas.as_mut().expect("gas allocated above")
    }

    /// `GasField::sync_mask` on the current cells, resampling only chunks changed since the last
    /// sync, then marks every chunk as synced. Only called where a sync happened before.
    fn sync_gas_mask(&mut self) {
        let (w, h) = (self.state.w, self.state.h);
        if let Some(g) = self.state.gas.as_mut() {
            let changes = ChunkChanges {
                bits: &self.chunk_dirty,
                cw: usize::from(self.cw),
            };
            #[cfg(test)]
            let changes = (!FULL_GAS_SYNC.with(core::cell::Cell::get)).then_some(changes);
            #[cfg(not(test))]
            let changes = Some(changes);
            g.sync_mask(&self.state.cells, w, h, self.mats.as_ref(), changes);
            for b in &mut self.chunk_dirty {
                *b &= !DIRTY_GAS;
            }
        }
    }

    /// Flags the gas obstacle mask for refresh in `step_gas` (only if gas is active).
    #[inline]
    pub(super) fn mark_gas_mask_dirty(&mut self) {
        if let Some(g) = self.state.gas.as_mut() {
            g.mask_dirty = true;
        }
    }

    /// Bare reactive burst fixture without a spell or terrain infusion.
    #[cfg(test)]
    fn emit_gas(&mut self, species: GasSpecies, wx: i32, wy: i32, rad_g: u8, amount: u16, by: u8) {
        self.emit_cloud(
            Vapor::Reactive(species),
            wx,
            wy,
            rad_g,
            amount,
            (by, Infusion::default()),
        );
    }

    fn emit_cloud(
        &mut self,
        species: Vapor,
        wx: i32,
        wy: i32,
        rad_g: u8,
        amount: u16,
        source: (u8, Infusion),
    ) {
        let (w, h) = (self.state.w, self.state.h);
        let ref_r = i32::from(rad_g).max(1);
        let scaled_r = GasField::scale_ref_radius(ref_r, w);
        let scaled_amt = if scaled_r < ref_r {
            (u32::from(amount) * ref_r as u32 / scaled_r as u32).min(u32::from(GAS_DENS_MAX)) as u16
        } else {
            amount
        };
        self.ensure_gas()
            .emit_species(species, wx, wy, w, h, scaled_r, scaled_amt, source);
    }

    /// Injects a radial wind/pressure impulse into the gas field (e.g. `tempest_burst`).
    #[allow(clippy::too_many_arguments)]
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
        // GasImpulse accepts ten cells, whereas EmitGas caps its radius at eight.
        let scaled_r = GasField::scaled_radius(i32::from(rad_g), w, 10);
        self.ensure_gas().inject_radial(
            wx,
            wy,
            w,
            h,
            scaled_r,
            i32::from(strength),
            0,
            steam_amt,
            gust_amt,
            by,
            false,
        );
    }

    /// Couples `Gust Wave` swift casts into an active gas field.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn gas_gust_jet(
        &mut self,
        wx: i32,
        wy: i32,
        dir_x_q14: i32,
        dir_y_q14: i32,
        len_px: i32,
        rad_px: i32,
        strength: i32,
        gust_amt: u16,
    ) {
        let (w, h) = (self.state.w, self.state.h);
        let Some(g) = self.state.gas.as_mut() else {
            return;
        };
        let len_g = GasField::world_radius_to_gas(len_px, w, h).clamp(3, 14);
        let rad_g = GasField::world_radius_to_gas(rad_px, w, h).clamp(2, 6);
        g.inject_jet(
            wx, wy, w, h, dir_x_q14, dir_y_q14, len_g, rad_g, strength, gust_amt,
        );
    }

    /// Couples explosions into an active gas field WITHOUT forcing a synchronous full-grid
    /// `sync_mask` inside `explode()` and WITHOUT spawning phantom flame/steam where there is no
    /// fuel (Opus S2).
    pub(super) fn gas_on_explosion(&mut self, wx: i32, wy: i32, radius: u16, by: u8) {
        let (w, h) = (self.state.w, self.state.h);
        let Some(g) = self.state.gas.as_mut() else {
            return;
        };
        let rad_g = GasField::world_radius_to_gas(i32::from(radius) * 3 / 2, w, h).clamp(2, 6);
        let strength = (i32::from(radius) * 42).clamp(260, 760);
        g.inject_radial(wx, wy, w, h, rad_g, strength, 2400, 0, 1100, by, true);
    }

    /// Ignites overlapping volatile gas clouds from a `spark_burst` (Opus S4).
    pub(super) fn gas_on_spark(&mut self, wx: i32, wy: i32, by: u8) {
        let (w, h) = (self.state.w, self.state.h);
        let Some(g) = self.state.gas.as_mut() else {
            return;
        };
        let rad_g = GasField::world_radius_to_gas(22, w, h).clamp(2, 4);
        g.inject_radial(wx, wy, w, h, rad_g, 380, 3000, 0, 700, by, true);
    }

    /// Condenses `Ether`/`Steam` into falling `Snow` CA flakes when hit by `Cryo`.
    pub(super) fn gas_on_cryo(&mut self, wx: i32, wy: i32, radius: i32) {
        let (w, h) = (self.state.w, self.state.h);
        let Some(g) = self.state.gas.as_mut() else {
            return;
        };
        let rad_g = GasField::world_radius_to_gas(radius, w, h).clamp(2, 5);
        let pts = g.cryo_condense(wx, wy, w, h, rad_g);
        let snow_mat = self
            .tables
            .materials
            .iter()
            .position(|m| m.name == "Snow")
            .and_then(|i| u8::try_from(i).ok())
            .map(MatId);
        if let Some(snow) = snow_mat {
            let key = tick_key(self.state.seed, self.state.tick, SALT_GAS ^ 1);
            for (sx, sy) in pts {
                if self.cell_mat(i32::from(sx), i32::from(sy)) == Some(MatId::AIR) {
                    let c = self.new_cell(snow, cell_rng(key, sx, sy));
                    self.put(sx, sy, c);
                }
            }
        }
    }

    /// Discharges `lightning_arc` through any connected `Brine` pool, zapping Artificers inside
    /// (using hitbox `centre()` per Opus S1). Returns `true` if a Brine pool was discharged.
    pub(super) fn gas_on_arc(
        &mut self,
        wx: i32,
        wy: i32,
        caster: SeatId,
        plume_pulse: bool,
        out: &mut Vec<SimEvent>,
    ) -> bool {
        let (w, h) = (self.state.w, self.state.h);
        let Some(g) = self.state.gas.as_mut() else {
            return false;
        };
        let hits = g.arc_electrify_brine(wx, wy, w, h);
        if hits.is_empty() {
            return false;
        }
        if !plume_pulse {
            if self.discharges.len() == crate::view::Discharge::KEPT {
                self.discharges.pop_front();
            }
            let cell = |&(x, y, _): &(i32, i32, u8)| {
                let (gx, gy) = GasField::world_to_gas(x, y, w, h);
                gy as u16 * GAS_W + gx as u16 // a cell of the field
            };
            self.discharges.push_back(crate::view::Discharge {
                tick: self.state.tick.wrapping_add(1),
                at: crate::Px { x: wx, y: wy },
                cells: hits.iter().map(cell).collect(),
            });
        }
        let shock_targets: Vec<usize> = self
            .state
            .artificers
            .iter()
            .enumerate()
            .filter(|(_, a)| a.standing())
            .filter(|(_, a)| {
                let c = a.centre();
                hits.iter()
                    .any(|&(hx, hy, _)| (hx - c.x).abs() <= 20 && (hy - c.y).abs() <= 22)
            })
            .map(|(i, _)| i)
            .collect();
        let t = self.tables.clone();
        for wi in shock_targets {
            status::tick(
                &t,
                &mut self.state.artificers[wi],
                if plume_pulse {
                    CHARGED_MIST
                } else {
                    FOG_LIGHTNING
                },
                DamageKind::Shock,
                DamageCause::Arc,
                Some(caster),
                out,
            );
        }
        true
    }

    /// What the clouds around a player do to them, credited to whoever made them. Sampled at the
    /// head, centre and feet like the statuses in [`Sim::step_gas`].
    pub(super) fn cloud_harm(&self, a: &super::actors::Artificer) -> [Option<Harm>; 4] {
        let Some(g) = self.state.gas.as_ref().filter(|_| a.standing()) else {
            return [None; 4];
        };
        let (w, h) = (self.state.w, self.state.h);
        let c = a.centre();
        let feet = (a.px().1 + i32::from(ARTIFICER_H) - 1).min(i32::from(h) - 1);
        let (_, _, _, _, _, steam, flame_c, owner_c) = g.sample_world(c.x, c.y, w, h);
        let (_, _, _, _, _, _, flame_f, owner_f) = g.sample_world(c.x, feet, w, h);
        let (_, _, _, _, _, _, flame_h, owner_h) = g.sample_world(c.x, a.px().1, w, h);
        let by = [owner_c, owner_f, owner_h]
            .into_iter()
            .find(|o| *o != NO_SEAT)
            .and_then(seat);
        let harm = |(_, hit, kind): (&str, u16, DamageKind), stain: StatusKind| Harm {
            hit,
            kind,
            cause: DamageCause::Status { stain: stain as u8 },
            by,
        };
        let flame = flame_c.max(flame_f).max(flame_h) >= BURN_DENSITY;
        let heavy = |y: i32| {
            let (kind, stain) = heavy_harm(&self.tables, g, (c.x, y), (w, h))?;
            let hit = if kind == DamageKind::Shock {
                CHARGED_MIST
            } else {
                CLOUD_DAMAGE[2].1
            };
            Some(harm(("", hit, kind), stain))
        };
        [
            flame.then(|| harm(CLOUD_DAMAGE[0], StatusKind::Burning)),
            (steam >= SCALD_DENSITY).then(|| harm(CLOUD_DAMAGE[1], StatusKind::Burning)),
            heavy(c.y),
            heavy(feet),
        ]
    }

    fn sync_gas_mask_if_due(&mut self) {
        let (w, h) = (self.state.w, self.state.h);
        let tick = self.state.tick;
        let needs_sync = self.state.gas.as_ref().is_some_and(|g| {
            g.mask_dirty
                || tick.is_multiple_of(MASK_RESYNC_TICKS)
                || g.last_world_w != w
                || g.last_world_h != h
                || g.hot.len() != GAS_N
        });
        if needs_sync {
            self.sync_gas_mask();
        }
    }

    /// A Gust Wave while somebody aims moves the clouds at once, for [`GUST_TICKS`]. Only the gas runs: it lights
    /// nothing, and nobody is pushed, stained or hurt by it.
    fn blow_waiting_gas(&mut self) {
        if self.state.turn.gust == 0 {
            return;
        }
        self.state.turn.gust -= 1;
        self.sync_gas_mask_if_due();
        let (w, h) = (self.state.w, self.state.h);
        let tables = self.tables.clone();
        if let Some(g) = self.state.gas.as_mut() {
            g.step(w, h, &tables.reactions.field);
        }
    }

    /// Steps the gas field, refreshes its obstacle mask deterministically, applies species forces
    /// & statuses using head/centre/feet sampling, and ignites flammable CA cells (Opus S1, S3, S4, S6).
    pub(super) fn step_gas(&mut self, out: &mut Vec<SimEvent>) {
        if self.state.gas.is_none() {
            return;
        }
        if self.stands && !self.state.gas.as_ref().is_some_and(|g| g.demo) {
            self.count_field_turn();
            self.blow_waiting_gas();
            return;
        }
        let (w, h) = (self.state.w, self.state.h);
        let tick = self.state.tick;
        let burn_as = self.tables.flags.burning_as;
        let lava = self.lava_mat_id();
        spell_profile!(self, phenomena_ns, self.step_phenomena(lava));
        self.condense_steam();
        self.sync_gas_mask_if_due();
        let (still_active, ignites) = {
            let g = self.state.gas.as_mut().expect("checked is_some");
            let (flowing, ignites) = g.step(w, h, &self.tables.reactions.field);
            (flowing || g.effects.anchored(), ignites)
        };

        // Ignite flammable CA cells recorded by `sync_mask` inside hot gas waves.
        if !ignites.is_empty() && burn_as != MatId::AIR {
            let key = tick_key(self.state.seed, tick, SALT_GAS ^ 2);
            for (ix, iy) in ignites {
                if let Some(m) = self.cell_mat(ix, iy)
                    && m != MatId::AIR
                {
                    let info = self.info(m);
                    if info.gas_class & GAS_FLAMMABLE != 0 {
                        let rr = cell_rng(key, ix as u16, iy as u16);
                        let c = self.new_cell(burn_as, rr);
                        self.put(ix as u16, iy as u16, c);
                    }
                }
            }
        }

        // Apply forces, statuses, and periodic hazards to Artificers & projectiles.
        let t = self.tables.clone();
        let mut ignite_queue: Vec<usize> = Vec::new();
        let mut heavy_stain_queue: Vec<(usize, StatusKind)> = Vec::new();
        {
            let g = self.state.gas.as_ref().expect("checked is_some");
            for (wi, a) in self.state.artificers.iter_mut().enumerate() {
                if !a.standing() {
                    continue;
                }
                let (_px, py) = a.px();
                let c = a.centre();
                let feet_y = (py + i32::from(ARTIFICER_H) - 1).min(i32::from(h) - 1);
                let (vx_c, vy_c, _, _, ether_c, steam_c, flame_c, _) =
                    g.sample_world(c.x, c.y, w, h);
                let (_, _, _, _, _, _, flame_f, _) = g.sample_world(c.x, feet_y, w, h);
                let (_, _, _, _, ether_h, _, flame_h, _) = g.sample_world(c.x, py, w, h);

                let ether = ether_c.max(ether_h);
                let steam = steam_c;
                let flame = flame_c.max(flame_f).max(flame_h);
                // Ether provides strong anti-gravity upward lift (Rule 12!).
                if ether >= 700 {
                    let lift = (i32::from(ether) * 145 / i32::from(GAS_DENS_MAX)).max(36);
                    a.vy = clamp_speed(a.vy - lift);
                    if ether >= 1200 {
                        a.grounded = false;
                    }
                }
                // Steam, combustion waves, and intense gusts violently shove Artificers (Rule 12!).
                let (cgx, cgy) = GasField::world_to_gas(c.x, c.y, w, h);
                let gust_c = g.gust[GasField::idx(cgx as usize, cgy as usize)];
                if steam >= 650 || flame >= 900 || gust_c >= 700 {
                    let scale = if flame >= 900 { 3 } else { 2 };
                    a.vx = clamp_speed(a.vx + i32::from(vx_c) * scale / 4);
                    a.vy = clamp_speed(a.vy + i32::from(vy_c) * scale / 4);
                    if flame >= 900 {
                        a.vy = clamp_speed(a.vy - 90);
                    }
                    if vx_c.abs() >= 200 || vy_c.abs() >= 200 || flame >= 900 {
                        a.grounded = false;
                    }
                }
                // What the clouds do to health is in `cloud_harm`.
                if flame >= BURN_DENSITY && tick.is_multiple_of(8) {
                    ignite_queue.push(wi);
                } else if tick.is_multiple_of(14) {
                    for y in [c.y, feet_y] {
                        if let Some((_, stain)) = heavy_harm(&t, g, (c.x, y), (w, h)) {
                            heavy_stain_queue.push((wi, stain));
                        }
                    }
                }
            }
            for b in &mut self.state.bodies {
                if !b.live() {
                    continue;
                }
                let (bx, by) = (b.x >> 8, b.y >> 8);
                let (vx, vy, m, br, ether, steam, fl, _) = g.sample_world(bx, by, w, h);
                if ether >= 700 {
                    let lift = (i32::from(ether) * 110 / i32::from(GAS_DENS_MAX)).max(28);
                    b.vy = b.node.velocity(b.vy - lift);
                }
                let (gx, gy) = GasField::world_to_gas(bx, by, w, h);
                let i = GasField::idx(gx as usize, gy as usize);
                let medium = m.max(br).max(ether).max(steam).max(fl).max(g.gust[i]);
                if steam >= 650
                    || ((g.neutral[i] == 0 || medium > 0) && (vx.abs() > 110 || vy.abs() > 110))
                {
                    b.vx = b.node.velocity(b.vx + i32::from(vx) / 4);
                    b.vy = b.node.velocity(b.vy + i32::from(vy) / 4);
                }
            }
        }
        let mut burn_rates = [0u8; STATUS_KINDS];
        burn_rates[StatusKind::Burning as usize] = 50;
        for wi in ignite_queue {
            status::ignite(&t, &mut self.state.artificers[wi], out);
            status::stain(&t, &mut self.state.artificers[wi], &burn_rates, out);
        }
        for (wi, stain) in heavy_stain_queue {
            let mut rates = [0u8; STATUS_KINDS];
            // Acid mist isn't water: that would wash the acid off again.
            if stain != StatusKind::Corroding {
                rates[StatusKind::Wet as usize] = 60;
            }
            if stain != StatusKind::Shocked {
                rates[stain as usize] = 50;
            }
            status::stain(&t, &mut self.state.artificers[wi], &rates, out);
        }

        if !still_active {
            self.state.gas = None;
        }
    }
}

/// The one kind of damage of the heavy cloud at `at`, which its colour tells, and the status that goes with it:
/// charged mist shocks, acid mist corrodes, any other chokes. Where two clouds meet a player can stand in both.
fn heavy_harm(
    t: &crate::Tables,
    g: &GasField,
    at: (i32, i32),
    (w, h): (u16, u16),
) -> Option<(DamageKind, StatusKind)> {
    let (gx, gy) = GasField::world_to_gas(at.0, at.1, w, h);
    let i = GasField::idx(gx as usize, gy as usize);
    if g.brine[i] < CHOKE_DENSITY {
        return None;
    }
    let element = g.effects.mist(i);
    Some(if element != MatId::AIR && element == t.flags.charged_as {
        (DamageKind::Shock, StatusKind::Shocked)
    } else if t.reactions.field.form(element).is_some_and(|f| f.corrosive) {
        (DamageKind::Corrode, StatusKind::Corroding)
    } else {
        (DamageKind::Choke, StatusKind::Choking)
    })
}

/// Validates an untrusted `GasField` inside a restored snapshot (Opus B2).
pub(super) fn validate_gas_field(g: &GasField) -> Result<(), crate::RestoreError> {
    if g.demo || g.demo_tick != 0 {
        return Err(crate::RestoreError::Malformed);
    }
    let ok_len = g.solid.len() == GAS_N
        && g.vx.len() == GAS_N
        && g.vy.len() == GAS_N
        && g.press.len() == GAS_N
        && g.neutral.len() == GAS_N
        && g.miasma.len() == GAS_N
        && g.brine.len() == GAS_N
        && g.ether.len() == GAS_N
        && g.steam.len() == GAS_N
        && g.flame.len() == GAS_N
        && g.gust.len() == GAS_N
        && g.owner.len() == GAS_N
        && g.hot.len() == GAS_N
        && g.flam_x.len() == GAS_N
        && g.flam_y.len() == GAS_N;
    if !ok_len {
        return Err(crate::RestoreError::Malformed);
    }
    let gw = usize::from(GAS_W);
    let gh = usize::from(GAS_H);
    // The scalar advection pass only overwrites interior cells. Reject
    // density on the permanent wall before it could enter shared scratch.
    let boundary = |i: usize| {
        g.solid[i] == 1
            && [
                g.neutral[i],
                g.miasma[i],
                g.brine[i],
                g.ether[i],
                g.steam[i],
                g.flame[i],
                g.gust[i],
            ] == [0; 7]
    };
    for gx in 0..gw {
        if !boundary(gx) || !boundary((gh - 1) * gw + gx) {
            return Err(crate::RestoreError::Malformed);
        }
    }
    for gy in 0..gh {
        if !boundary(gy * gw) || !boundary(gy * gw + gw - 1) {
            return Err(crate::RestoreError::Malformed);
        }
    }
    if g.solid.iter().any(|&s| s > 1)
        || g.hot.iter().any(|&h| h > 1)
        || g.owner
            .iter()
            .any(|&o| o != NO_SEAT && usize::from(o) >= MAX_SEATS)
        || g.vx.iter().any(|&v| i32::from(v).abs() > MAX_VEL)
        || g.vy.iter().any(|&v| i32::from(v).abs() > MAX_VEL)
        || g.press.iter().any(|&p| i32::from(p).abs() > MAX_PRESS)
        || g.neutral.iter().any(|&d| d > GAS_DENS_MAX)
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
    use crate::sim::ca::Effect;
    use crate::sim::stamp::{StampRule, StampShape};
    use crate::tables::FlagOp;
    use crate::{MatchInit, TickInput};
    use std::sync::Arc;

    fn test_sim() -> Sim {
        let t = Arc::new(crate::Tables::phase1_stub());
        let mut init = MatchInit::duel(7, &t);
        init.config.mode = crate::MatchMode::Sandbox;
        init.seats.truncate(1);
        init.level.w = 512;
        init.level.h = 288;
        init.level.cells = vec![MatId::AIR; 512 * 288];
        for x in 0..512 {
            init.level.cells[280 * 512 + x] = MatId(1);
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
    fn field_contact_thresholds_and_inert_rules_drive_the_solver() {
        let mut sim = test_sim();
        let data = sim.tables.clone();
        let fresh = sim.ensure_gas().clone();
        let i = GasField::idx(22, 18);
        for channel in [
            VaporChannel::Fuel,
            VaporChannel::Buoyant,
            VaporChannel::Heavy,
        ] {
            let mut rules = data.reactions.field.clone();
            let above = rules.heating[channel as usize].unwrap().above;
            let reacts = |field: &FieldReactions, n: u16| {
                let mut g = fresh.clone();
                g.hot[i] = 1;
                match channel {
                    VaporChannel::Fuel => g.miasma[i] = n,
                    VaporChannel::Buoyant => g.ether[i] = n,
                    VaporChannel::Heavy => g.brine[i] = n,
                    _ => unreachable!(),
                }
                g.step(512, 288, field);
                if channel == VaporChannel::Heavy {
                    g.steam[i] > 0
                } else {
                    g.flame[i] > 0
                }
            };
            assert!(!reacts(&rules, above));
            assert!(reacts(&rules, above + 1));
            rules.heating[channel as usize].as_mut().unwrap().above += 1;
            assert!(!reacts(&rules, above + 1));
            assert!(reacts(&rules, above + 2));
            rules.heating[channel as usize] = None;
            assert!(!reacts(&rules, GAS_DENS_MAX));
        }
    }

    #[test]
    fn flooded_field_bounds_ignition_conduction_and_snow_work() {
        let mut sim = test_sim();
        let data = sim.tables.clone();
        // One real fuel sample in each open coarse cell. A restored mask
        // must derive the same contact coordinates from the actual arena.
        let wood = MatId(
            data.materials
                .iter()
                .position(|m| m.name == "Wood")
                .unwrap() as u8,
        );
        for y in 1..GAS_H - 1 {
            for x in 1..GAS_W - 1 {
                let c = sim.new_cell(wood, 0);
                sim.put(x * 8, y * 8, c);
            }
        }
        let g = sim.ensure_gas();
        for i in 0..GAS_N {
            if g.solid[i] == 0 {
                assert_ne!(g.flam_x[i], u16::MAX);
                g.flame[i] = GAS_DENS_MAX;
                g.steam[i] = GAS_DENS_MAX;
                g.ether[i] = GAS_DENS_MAX;
                g.brine[i] = GAS_DENS_MAX;
            }
        }
        assert_eq!(
            g.arc_electrify_brine(240, 144, 512, 288).len(),
            BRINE_ARC_FLOOD_CAP
        );
        assert_eq!(
            g.cryo_condense(240, 144, 512, 288, 6).len(),
            MAX_SNOW_SPAWNS_PER_TICK
        );
        let (_, sources) = g.step(512, 288, &data.reactions.field);
        assert_eq!(sources.len(), MAX_CA_IGNITES_PER_TICK);
        let mut restored = Sim::restore(data, &sim.snapshot()).unwrap();
        for _ in 0..12 {
            sim.tick(TickInput::default(), &mut Vec::new());
            restored.tick(TickInput::default(), &mut Vec::new());
            assert_eq!(sim.state_hash(), restored.state_hash());
        }
    }

    #[test]
    fn reaction_at_the_gas_boundary_cannot_become_miasma_after_restore() {
        let mut sim = test_sim();
        sim.emit_gas(GasSpecies::Steam, 200, 120, 3, 3600, 0);
        let mut out = Vec::new();
        sim.tick(TickInput::default(), &mut out);
        // Between obstacle-mask refreshes, quench lava on the left edge and
        // under the ceiling. Neither vapor nor its upper puff can use a wall.
        let steam = sim
            .tables
            .materials
            .iter()
            .position(|m| m.name == "Steam")
            .unwrap();
        let vapor = sim.new_cell(MatId(steam as u8), 0);
        for (x, y) in [(0, 232), (200, 8)] {
            sim.reaction_product(x, y, vapor);
        }
        let g = sim.ensure_gas();
        assert_eq!(g.steam[GasField::idx(0, 28)], 0);
        assert_eq!(g.steam[GasField::idx(25, 0)], 0);
        assert!(g.steam[GasField::idx(25, 1)] > 0);
        sim.tick(TickInput::default(), &mut out);
        // Dirty scratch is not state. Its old edge value must not migrate
        // into Miasma on a peer that did not take the snapshot.
        sim.ensure_gas().d_tmp[GasField::idx(0, 28)] = 320;
        let mut restored = Sim::restore(sim.tables().clone(), &sim.snapshot()).unwrap();
        sim.tick(TickInput::default(), &mut out);
        restored.tick(TickInput::default(), &mut out);
        assert_eq!(sim.state_hash(), restored.state_hash());
        assert!(sim.gas_snapshot().unwrap().miasma.iter().all(|&d| d == 0));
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
        assert!(y1_b > y0_b + 300, "Brine must sink: {y0_b} -> {y1_b}");
        assert!(y1_e < y0_e - 300, "Ether must rise: {y0_e} -> {y1_e}");
    }

    #[test]
    fn miasma_flame_wave_is_mirror_symmetric() {
        // Opus B1 regression test: raster-order propagation previously flashed the entire right
        // half in a single tick while burning left at 1 cell/tick.
        let mut sim = test_sim();
        let g = sim.ensure_gas();
        let cy = 18usize;
        for gx in 12..=52usize {
            let i = GasField::idx(gx, cy);
            g.miasma[i] = 2800;
        }
        let mid = GasField::idx(32, cy);
        g.flame[mid] = 2500;
        let mut out = Vec::new();
        sim.tick(TickInput::default(), &mut out);
        let snap = sim.gas_snapshot().unwrap();
        let mut left_reach = 0usize;
        let mut right_reach = 0usize;
        for d in 1..=20usize {
            if snap.flame[GasField::idx(32 - d, cy)] > 200 {
                left_reach = d;
            }
            if snap.flame[GasField::idx(32 + d, cy)] > 200 {
                right_reach = d;
            }
        }
        assert_eq!(
            left_reach, right_reach,
            "flame wave must expand symmetrically (left={left_reach}, right={right_reach})"
        );
        assert!(
            left_reach == 1,
            "expected 1-cell wave front on tick 1, got {left_reach}"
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
    fn flame_wave_burns_and_launches_an_unoiled_actor() {
        let mut sim = test_sim();
        let c = sim.state.artificers[0].centre();
        let hp = sim.state.artificers[0].hp;
        sim.emit_gas(GasSpecies::Miasma, c.x, c.y, 5, GAS_DENS_MAX, 0);
        sim.gas_on_spark(c.x, c.y, 0);
        sim.state.tick = 8;
        sim.step_gas(&mut Vec::new());
        let harm = sim.cloud_harm(&sim.state.artificers[0])[0].expect("in the flames");
        assert_eq!((harm.hit, harm.by), (5, Some(SeatId(0))));
        let actor = &sim.state.artificers[0];
        assert_eq!(
            actor.hp, hp,
            "the flames take health over time, not at once"
        );
        assert!(actor.stains[StatusKind::Burning as usize] >= 40);
        assert!(!actor.grounded && actor.vy < 0);
    }

    #[test]
    fn brine_pit_chokes_grounded_actor_at_feet() {
        // Opus S1 regression test: a thin Brine layer at feet height must still choke the actor
        // even when head/centre cell has zero Brine.
        let mut sim = test_sim();
        // Stand cleanly on the y=280 floor: ay=266 -> head/centre in gy=33, feet_y=279 in gy=34.
        sim.state.artificers[0].y = 266 << 8;
        let (ax, ay) = sim.state.artificers[0].px();
        let feet_y = ay + i32::from(ARTIFICER_H) - 1;
        let hp0 = sim.state.artificers[0].hp;
        let (gx, gy) = GasField::world_to_gas(ax + 4, feet_y, 512, 288);
        assert_eq!(gy, 34, "feet must sit in open bottom row just above border");
        let g = sim.ensure_gas();
        g.brine[GasField::idx(gx as usize, gy as usize)] = 2800;
        let mut out = Vec::new();
        // Sample on the first Brine hazard tick.
        sim.state.tick = 14;
        sim.step_gas(&mut out);
        assert!(sim.state.artificers[0].stains[StatusKind::Choking as usize] > 0);
        sim.ensure_gas().brine[GasField::idx(gx as usize, gy as usize)] = 2800;
        for _ in 0..60 {
            sim.contact_artificers(None, &mut out);
        }
        assert_eq!(
            sim.state.artificers[0].hp,
            hp0 - 4,
            "grounded actor with Brine at feet chokes for 4 a tick"
        );
    }

    /// A cloud does the one kind of damage that its colour tells.
    #[test]
    fn each_heavy_cloud_has_its_own_kind_of_damage() {
        let mut t = crate::Tables::phase1_stub();
        let (acid, charged, slime) = (MatId(3), MatId(4), MatId(5));
        t.flags.charged_as = charged;
        t.reactions.field.forms = vec![None; 8];
        for (element, corrosive) in [(acid, true), (charged, false), (slime, false)] {
            t.reactions.field.forms[usize::from(element.0)] = Some(crate::tables::VaporForm {
                element,
                channel: crate::tables::VaporChannel::Heavy,
                settles: None,
                cold: false,
                corrosive,
            });
        }
        for (element, kind, stain) in [
            (acid, DamageKind::Corrode, Some(StatusKind::Corroding)),
            (charged, DamageKind::Shock, None),
            (slime, DamageKind::Choke, Some(StatusKind::Choking)),
            (MatId::AIR, DamageKind::Choke, Some(StatusKind::Choking)),
        ] {
            let mut sim = test_sim();
            sim.tables = Arc::new(t.clone());
            // Above the lowest row, which is wall for gas.
            sim.state.artificers[0].y = 200 << 8;
            let c = sim.state.artificers[0].centre();
            let infusion = t
                .reactions
                .field
                .form(element)
                .map_or(Infusion::default(), Infusion::from_form);
            let (gx, gy) = GasField::world_to_gas(c.x, c.y, 512, 288);
            let g = sim.ensure_gas();
            g.effects.clouds = vec![Infusion::default(); GAS_N];
            g.effects.mists = vec![MatId::AIR; GAS_N];
            for (dx, dy) in (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))) {
                let (x, y) = (gx + dx, gy + dy);
                if (1..i32::from(GAS_W) - 1).contains(&x) && (1..i32::from(GAS_H) - 1).contains(&y)
                {
                    let i = GasField::idx(x as usize, y as usize);
                    g.brine[i] = GAS_DENS_MAX;
                    g.effects.clouds[i] = infusion;
                    g.effects.mists[i] = element;
                }
            }
            let harms: Vec<_> = sim
                .cloud_harm(&sim.state.artificers[0])
                .into_iter()
                .flatten()
                .collect();
            // On the next tick at which a cloud stains.
            sim.state.tick = 14;
            sim.step_gas(&mut Vec::new());
            let w = &sim.state.artificers[0];
            assert!(
                !harms.is_empty()
                    && harms
                        .iter()
                        .all(|h| (h.kind, h.hit) == (kind, if element == charged { 2 } else { 4 })),
                "{element:?}: {harms:?}"
            );
            assert_eq!(
                w.stains[StatusKind::Corroding as usize] > 0,
                stain == Some(StatusKind::Corroding)
            );
            assert_eq!(
                w.stains[StatusKind::Choking as usize] > 0,
                stain == Some(StatusKind::Choking)
            );
            assert_eq!(
                w.stains[StatusKind::Wet as usize] > 0,
                element != acid,
                "acid mist would wash itself off"
            );
        }
    }

    /// A new life's shield holds against clouds as it does against cells.
    #[test]
    fn a_spawn_shield_covers_clouds() {
        let lost = |invuln: u16| {
            let sim = test_sim();
            let mut init = crate::MatchInit::duel(7, &sim.tables);
            init.config.mode = crate::MatchMode::Live;
            let mut sim = Sim::new(sim.tables.clone(), &init).expect("live");
            let before = sim.state.artificers[0].hp;
            for _ in 0..60 {
                sim.state.live.as_mut().expect("live").actors[0].invuln = invuln;
                let c = sim.state.artificers[0].centre();
                let (gx, gy) = GasField::world_to_gas(c.x, c.y, sim.state.w, sim.state.h);
                for (x, y) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (gx + x, gy + y))) {
                    if x >= 0 && y >= 0 && x < i32::from(GAS_W) && y < i32::from(GAS_H) {
                        let i = GasField::idx(x as usize, y as usize);
                        sim.ensure_gas().brine[i] = GAS_DENS_MAX;
                    }
                }
                sim.tick_multi(&[TickInput::default(); 2], &mut Vec::new());
            }
            before - sim.state.artificers[0].hp
        };
        assert!(lost(0) >= 6, "{}", lost(0));
        assert_eq!(lost(60), 0);
    }

    /// Of one kind only the worst counts, whether cloud or cell; different kinds add up. The player's statuses
    /// change each kind on its own.
    #[test]
    fn clouds_and_cells_add_up_by_kind() {
        const HOT: MatId = MatId(2);
        let lost = |hit: u16, clouds: [bool; 3], coat: Option<StatusKind>| {
            let mut sim = test_sim();
            let mut t = (*sim.tables).clone();
            t.materials[usize::from(HOT.0)].contact_damage = Some(crate::tables::ContactDamage {
                per_tick: hit,
                kind: DamageKind::Shock,
            });
            t.statuses = [
                (StatusKind::Oiled, DamageKind::Burn),
                (StatusKind::Wet, DamageKind::Shock),
            ]
            .map(|(kind, dk)| crate::tables::StatusProps {
                kind,
                threshold: 30,
                duration_turns: 2,
                modifiers: vec![crate::tables::StatusMod::DamageTakenPct { kind: dk, pct: 100 }],
            })
            .to_vec();
            sim.tables = std::sync::Arc::new(t);
            let c = sim.state.artificers[0].centre();
            if hit > 0 {
                let cell = sim.new_cell(HOT, 0);
                sim.put(c.x as u16, c.y as u16, cell);
            }
            let (gx, gy) = GasField::world_to_gas(c.x, c.y, 512, 288);
            let i = GasField::idx(gx as usize, gy as usize);
            let g = sim.ensure_gas();
            for (field, on) in [&mut g.flame, &mut g.steam, &mut g.brine]
                .into_iter()
                .zip(clouds)
            {
                field[i] = if on { 3000 } else { 0 };
            }
            if let Some(k) = coat {
                sim.state.artificers[0].stains[k as usize] = 100;
            }
            let before = sim.state.artificers[0].hp;
            // Within one tick, however long.
            for _ in 0..20 {
                sim.contact_artificers(None, &mut Vec::new());
            }
            before - sim.state.artificers[0].hp
        };
        let all = [true; 3];
        assert_eq!(
            lost(0, all, None),
            5 + 4,
            "flames and brine; the steam burns less"
        );
        assert_eq!(lost(20, [false; 3], None), 20);
        assert_eq!(lost(20, all, None), 20 + 5 + 4);
        assert_eq!(lost(20, all, Some(StatusKind::Oiled)), 20 + 10 + 4);
        assert_eq!(lost(9, all, Some(StatusKind::Wet)), 18 + 5 + 4);
    }

    #[test]
    fn brine_conducts_lightning_and_damages_artificer_in_pool() {
        let mut sim = test_sim();
        let (ax, ay) = sim.state.artificers[0].px();
        let hp0 = sim.state.artificers[0].hp;
        sim.emit_gas(GasSpecies::Brine, ax, ay, 4, 3400, 0);
        let mut out = Vec::new();
        sim.gas_on_arc(ax - 24, ay, SeatId(0), true, &mut out);
        assert_eq!(sim.state.artificers[0].hp, hp0 - CHARGED_MIST);
        sim.emit_gas(GasSpecies::Brine, ax, ay, 4, 3400, 0);
        sim.gas_on_arc(ax - 24, ay, SeatId(0), false, &mut out);
        assert!(
            sim.state.artificers[0].hp == hp0 - FOG_LIGHTNING,
            "lightning through Brine pool must shock Artificer inside"
        );
        sim.emit_gas(GasSpecies::Brine, ax, ay, 4, 3400, 0);
        sim.gas_on_arc(ax - 24, ay, SeatId(0), false, &mut out);
        assert_eq!(
            sim.state.artificers[0].hp,
            hp0 - FOG_LIGHTNING,
            "a second discharge in the same tick adds nothing"
        );
    }

    #[test]
    fn spark_ignites_miasma_and_painted_wall_syncs_mask() {
        let mut sim = test_sim();
        sim.emit_gas(GasSpecies::Miasma, 200, 140, 3, 3400, 0);
        sim.gas_on_spark(200, 140, 0);
        assert!(
            sim.gas_snapshot().unwrap().flame.iter().any(|&f| f > 0),
            "spark must ignite Miasma"
        );
        // Paint a solid wall and step past MASK_RESYNC_TICKS (8).
        // Through `put`, like every cell write: the mask resync sees changed chunks only.
        for y in 120..160u16 {
            for x in 248..264u16 {
                let c = crate::Cell {
                    mat: MatId(1),
                    ..crate::Cell::AIR
                };
                sim.put(x, y, c);
            }
        }
        let mut out = Vec::new();
        for _ in 0..10 {
            sim.tick(TickInput::default(), &mut out);
        }
        let g = sim.state.gas.as_ref().unwrap();
        let (gx, gy) = GasField::world_to_gas(256, 140, 512, 288);
        assert_eq!(
            g.solid[GasField::idx(gx as usize, gy as usize)],
            1,
            "painted wall must block gas after deterministic mask resync"
        );
    }

    #[test]
    fn snapshot_restore_round_trips_and_rejects_hostile_gas() {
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

        let base = sim.state.gas.clone().unwrap();
        let mut bad_dens = base.clone();
        bad_dens.miasma[100] = GAS_DENS_MAX + 50;
        assert!(validate_gas_field(&bad_dens).is_err());

        let mut bad_demo = base.clone();
        bad_demo.demo = true;
        assert!(validate_gas_field(&bad_demo).is_err());

        let mut bad_owner = base.clone();
        bad_owner.owner[100] = 200;
        assert!(validate_gas_field(&bad_owner).is_err());

        let mut bad_border = base;
        bad_border.solid[5] = 0;
        assert!(validate_gas_field(&bad_border).is_err());
    }

    #[test]
    fn jet_wraps_a_pillar_and_fire_follows_before_sleep() {
        let mut sim = test_sim();
        for y in 112..176 {
            for x in 248..264 {
                sim.state.cells[y * 512 + x].mat = MatId(1);
            }
        }
        let mut events = Vec::new();
        let mut above = 0;
        let mut below = 0;
        let mut behind = 0;
        let mut flame = 0;
        for tick in 1..=900 {
            if tick <= 42 {
                sim.ensure_gas().inject_gas_stream(
                    (Vapor::Reactive(GasSpecies::Miasma), GAS_DENS_MAX, 5, 100, 1),
                    (140, 144),
                    (247, 144),
                    (16384, 0),
                    (0, Infusion::default()),
                    tick,
                );
            }
            if tick == 50 {
                sim.gas_on_spark(224, 144, 0);
            }
            sim.tick(TickInput::default(), &mut events);
            let Some(g) = sim.state.gas.as_ref() else {
                eprintln!(
                    "wrap above={above} below={below} behind={behind} flame={flame} slept={tick}"
                );
                assert!(above > 500 && below > 500 && behind > 250 && flame > 500);
                return;
            };
            for y in 10..26 {
                for x in 31..36 {
                    let i = GasField::idx(x, y);
                    match (x, y) {
                        (_, 10..=13) => above = above.max(g.miasma[i]),
                        (_, 22..=25) => below = below.max(g.miasma[i]),
                        (31..=32, _) => assert_eq!((g.miasma[i], g.flame[i]), (0, 0)),
                        _ => {
                            behind = behind.max(g.miasma[i]);
                            flame = flame.max(g.flame[i]);
                        }
                    }
                }
            }
        }
        panic!("spent stream still active after 900 ticks");
    }

    #[test]
    fn radial_impulse_retains_falloff_instead_of_clipping_every_ring() {
        let mut sim = test_sim();
        let g = sim.ensure_gas();
        g.inject_radial(256, 144, 512, 288, 10, MAX_VEL, 0, 1800, 3200, 0, false);
        let inner = g.vx[GasField::idx(33, 18)];
        let outer = g.vx[GasField::idx(41, 18)];
        assert!(inner > 950 && outer > 100 && outer < 250);
        assert_eq!(g.vx[GasField::idx(23, 18)], -outer);
    }

    #[test]
    fn high_velocity_does_not_advect_through_a_single_tile_wall() {
        let mut sim = test_sim();
        let g = sim.ensure_gas();
        let i = GasField::idx(30, 18);
        g.solid[i - 1] = 1;
        g.vx[i] = MAX_VEL as i16;
        g.miasma[i - 4] = GAS_DENS_MAX;
        g.sync_walls();
        g.advect_vapor(false, &[u64::MAX; rows::H]);
        assert_eq!(g.miasma[i], 0);
    }

    #[test]
    fn lone_emitted_cloud_sleeps_promptly() {
        // Finding 1 regression: residual border velocity (`max_v=8..9`) must not keep the gas
        // field awake once all species and gust densities decay to zero.
        let mut sim = test_sim();
        sim.emit_gas(GasSpecies::Miasma, 256, 140, 3, 3400, 0);
        // Seed residual border-adjacent velocity as left behind by advection/projection.
        let g = sim.ensure_gas();
        g.vx[GasField::idx(1, 18)] = 9;
        g.vy[GasField::idx(62, 18)] = -9;

        let mut out = Vec::new();
        let mut slept_at = None;
        for t in 1..=900 {
            sim.tick(TickInput::default(), &mut out);
            if sim.gas_snapshot().is_none() {
                slept_at = Some(t);
                break;
            }
        }
        assert!(
            slept_at.is_some(),
            "lone Miasma cloud must sleep within 900 ticks (residual max_d={})",
            sim.gas_snapshot()
                .map(|s| s
                    .miasma
                    .iter()
                    .chain(&s.brine)
                    .chain(&s.ether)
                    .chain(&s.steam)
                    .chain(&s.flame)
                    .chain(&s.gust)
                    .copied()
                    .max()
                    .unwrap_or(0))
                .unwrap_or(0)
        );
    }

    #[test]
    fn zero_density_clears_residual_velocity_and_pressure() {
        let mut g = GasField::new();
        g.solid[GasField::idx(1, 1)] = 0;
        g.vx[GasField::idx(1, 1)] = 12;
        g.vy[GasField::idx(2, 2)] = -11;
        g.press[GasField::idx(3, 3)] = 17;
        let (still_active, _) = g.step(512, 288, &crate::Tables::phase1_stub().reactions.field);
        assert!(!still_active, "empty-density field must sleep immediately");
        assert!(g.vx.iter().all(|&v| v == 0), "residual vx must be cleared");
        assert!(g.vy.iter().all(|&v| v == 0), "residual vy must be cleared");
        assert!(
            g.press.iter().all(|&p| p == 0),
            "residual pressure must be cleared"
        );
    }

    fn test_sim_sized(w: u16, h: u16) -> Sim {
        let t = Arc::new(crate::Tables::phase1_stub());
        let mut init = MatchInit::duel(7, &t);
        init.config.mode = crate::MatchMode::Sandbox;
        init.seats.truncate(1);
        init.level.w = w;
        init.level.h = h;
        init.level.cells = vec![MatId::AIR; usize::from(w) * usize::from(h)];
        for x in 0..usize::from(w) {
            init.level.cells[usize::from(h - 8) * usize::from(w) + x] = MatId(1);
        }
        init.level.spawns = vec![(w / 2, h - 24)];
        Sim::new(t, &init).expect("sim")
    }

    #[test]
    fn medium_and_large_maps_preserve_gas_mass() {
        // Finding 3 regression: emitting on Medium (768x432) and Large (1024x576) must not
        // collapse gas cloud mass 5x-19x compared to Small (512x288).
        for (rad, amt, max_ratio) in [(3u8, 3400u16, 2u64), (5u8, 3800u16, 3u64)] {
            let mut masses = Vec::new();
            for (w, h) in [(512u16, 288u16), (768, 432), (1024, 576)] {
                let mut sim = test_sim_sized(w, h);
                sim.emit_gas(
                    GasSpecies::Miasma,
                    i32::from(w) / 2,
                    i32::from(h) / 2,
                    rad,
                    amt,
                    0,
                );
                let snap = sim.gas_snapshot().unwrap();
                let mass: u64 = snap.miasma.iter().map(|&d| u64::from(d)).sum();
                masses.push(mass);
            }
            let (s_mass, m_mass, l_mass) = (masses[0], masses[1], masses[2]);
            assert!(
                s_mass <= m_mass * max_ratio && s_mass <= l_mass * max_ratio,
                "rad={rad} mass collapsed: small={s_mass}, med={m_mass}, large={l_mass}"
            );
            assert!(
                GasField::scale_ref_radius(i32::from(rad), 768) >= 2
                    && GasField::scale_ref_radius(i32::from(rad), 1024) >= 2,
                "rad={rad} must stay >= 2 gas cells on Medium/Large"
            );
        }
    }

    fn plume_node(sim: &Sim) -> crate::sim::spell::Node {
        let mut node = sim.node_of(0, 0, 0).unwrap();
        node.kind = crate::tables::DeliveryKind::Brush;
        node.range = 116;
        node.gas_emit = Some((GasSpecies::Brine, GAS_DENS_MAX, 5));
        node
    }

    #[test]
    fn contact_magic_changes_only_the_first_exposed_layer() {
        let stone = MatId(2);
        let ice = MatId(6);
        for dig in [false, true] {
            let mut sim = test_sim();
            for y in 160..176 {
                for x in 180..340 {
                    sim.put(
                        x,
                        y,
                        Cell {
                            mat: stone,
                            ..Cell::AIR
                        },
                    );
                }
            }
            let mut n = plume_node(&sim);
            n.erode = dig;
            n.deposit = (!dig).then_some(ice);
            sim.emit_spell_gas(&n, (256, 148), 0);
            sim.step_phenomena(MatId::AIR);
            let changed = (180..340)
                .filter(|&x| {
                    if dig {
                        sim.cell_mat(x, 160) == Some(MatId::AIR)
                    } else {
                        sim.cell_mat(x, 159) == Some(ice)
                    }
                })
                .count();
            assert!((6..=32).contains(&changed));
            assert!((180..340).all(|x| sim.cell_mat(x, 161) == Some(stone)));
            assert!((180..340).all(|x| sim.cell_mat(x, 158) == Some(MatId::AIR)));
        }
    }

    #[test]
    fn channeled_plume_enchants_terrain_and_discharges_on_the_final_tick() {
        use crate::sim::spell::{BRUSH_TICKS, Origin};
        let mut sim = test_sim();
        let mut n = plume_node(&sim);
        n.deposit = Some(MatId(6));
        n.lightning = true;
        n.blast = Some(0);
        let mut events = Vec::new();
        sim.launch(
            Origin {
                ray: 0,
                journey: 0,
                owner: 0,
                book: 0,
                slot: 0,
                x: 182,
                y: 276,
                motion: (0, 0),
            },
            0,
            &n,
            (crate::trig::Q14, 0),
            100,
            &mut events,
        );
        for _ in 1..BRUSH_TICKS {
            sim.tick(TickInput::default(), &mut events);
        }
        assert!(sim.cells().iter().any(|c| c.mat == MatId(6)));
        assert!(sim.state.effects.is_empty());
        events.clear();
        sim.step_bodies(&mut events);
        assert!(sim.state.bodies.is_empty());
        assert!(events.iter().any(|e| matches!(e, SimEvent::Impact { .. })));
        assert!(
            sim.state
                .effects
                .iter()
                .any(|e| matches!(e, crate::sim::ca::Effect::Explode { .. }))
        );
    }

    #[test]
    fn active_vortex_pulls_without_keeping_a_body_alive_and_ages_per_turn() {
        let t = Arc::new(crate::Tables::phase1_stub());
        let mut init = MatchInit::duel(7, &t);
        init.config.phase_ticks.intro = 1;
        init.config.phase_ticks.action = Some(2);
        init.config.phase_ticks.resolve = 1;
        let mut sim = Sim::new(t, &init).unwrap();
        let mut n = plume_node(&sim);
        n.vortex_radius = 80;
        n.vortex_strength = 96;
        n.duration = 300;
        let a = sim.state.artificers[0].centre();
        sim.anchor_phenomenon(&n, a.x + 32, a.y - 28, 0);
        let mut events = Vec::new();
        sim.step_bodies(&mut events);
        assert!(sim.state.artificers[0].vx > 0);
        assert!(sim.state.bodies.is_empty());
        assert_eq!(sim.active_phenomena().next().unwrap().left, 3);
        for turn in 1..=3 {
            while sim.turn().turn < turn {
                sim.tick(TickInput::default(), &mut events);
            }
            assert_eq!(sim.turn().turn, turn);
            let remaining = sim.active_phenomena().next().map_or(0, |a| a.left);
            assert_eq!(remaining, 3 - turn as u16);
        }
    }

    #[test]
    fn paid_duration_holds_the_pool_and_combustion_can_consume_it() {
        let mut sim = test_sim();
        let mut n = plume_node(&sim);
        n.gas_emit = Some((GasSpecies::Miasma, GAS_DENS_MAX, 4));
        n.duration = 400;
        sim.emit_spell_gas(&n, (256, 144), 0);
        let mut events = Vec::new();
        for _ in 0..500 {
            sim.tick(TickInput::default(), &mut events);
        }
        let centre = GasField::idx(32, 18);
        assert!(sim.gas_snapshot().unwrap().miasma[centre] > 500);
        sim.gas_on_spark(256, 144, 0);
        sim.step_phenomena(MatId::AIR);
        assert_eq!(sim.gas_snapshot().unwrap().miasma[centre], 0);
        assert!(sim.gas_snapshot().unwrap().flame[centre] > 0);
    }

    #[test]
    fn volcanic_vent_repeats_and_enchanted_snapshots_resume_exactly() {
        let mut sim = test_sim();
        let mut n = plume_node(&sim);
        n.volcano = true;
        n.deposit = Some(MatId(6));
        n.duration = 200;
        sim.anchor_phenomenon(&n, 330, 278, 0);
        sim.emit_spell_gas(&n, (230, 266), 0);
        let mut events = Vec::new();
        sim.tick(TickInput::default(), &mut events);
        assert!(sim.cells().iter().any(|c| c.mat == MatId(12)));
        assert!(sim.cells().iter().any(|c| c.mat == MatId(2)));
        let mut restored = Sim::restore(sim.tables.clone(), &sim.snapshot()).unwrap();
        for _ in 0..90 {
            sim.tick(TickInput::default(), &mut events);
            restored.tick(TickInput::default(), &mut events);
        }
        assert_eq!(sim.state_hash(), restored.state_hash());
        assert!(
            sim.cells()[224 * 512..257 * 512]
                .iter()
                .any(|c| c.mat == MatId(12))
        );
        sim.ensure_gas().effects.clouds.pop();
        assert!(Sim::restore(sim.tables.clone(), &sim.snapshot()).is_err());
        for x in 100..120 {
            restored.anchor_phenomenon(&n, x, 278, 0);
        }
        assert_eq!(restored.active_phenomena().count(), 16);
    }

    #[test]
    fn a_vent_drops_to_the_first_ground_and_stays_put_over_a_bottomless_gap() {
        let mut sim = test_sim();
        let mut n = plume_node(&sim);
        n.volcano = true;
        n.duration = 200;
        let floor = (100..288).find(|&y| sim.blocks(330, y)).unwrap();
        assert_eq!(
            sim.anchor_phenomenon(&n, 330, 100, 0),
            crate::Px {
                x: 330,
                y: floor - 1
            }
        );
        // Open the column all the way out of the arena.
        for y in 0..288 {
            sim.state.cells[y * 512 + 400] = Cell::default();
        }
        let gap = crate::Px { x: 400, y: 100 };
        assert_eq!(sim.anchor_phenomenon(&n, gap.x, gap.y, 0), gap);
        // A field without a vent never moves.
        n.volcano = false;
        n.vortex_radius = 40;
        assert_eq!(
            sim.anchor_phenomenon(&n, 330, 100, 0),
            crate::Px { x: 330, y: 100 }
        );
        assert_eq!(sim.active_phenomena().count(), 3);
    }

    #[test]
    fn sparks_cannot_ignite_a_neutral_pool_or_end_its_paid_duration() {
        let mut s = test_sim();
        let mut n = plume_node(&s);
        n.neutral_gas = true;
        n.duration = 400;
        s.emit_spell_gas(&n, (256, 144), 0);
        s.gas_on_spark(256, 144, 0);
        let mut events = vec![];
        for _ in 0..440 {
            s.tick(TickInput::default(), &mut events);
        }
        let snap = s.gas_snapshot().unwrap();
        assert!(snap.neutral.iter().any(|&d| d > 500));
        assert!(snap.flame.iter().chain(&snap.miasma).all(|&d| d == 0));
        s.ensure_gas().neutral[0] = 42;
        assert!(Sim::restore(s.tables.clone(), &s.snapshot()).is_err());
        s.ensure_gas().neutral[0] = 0;
        s.ensure_gas().neutral[99] = GAS_DENS_MAX + 1;
        assert!(Sim::restore(s.tables.clone(), &s.snapshot()).is_err());
        s.ensure_gas().neutral.pop();
        assert!(Sim::restore(s.tables.clone(), &s.snapshot()).is_err());
    }

    #[test]
    fn repulsion_reverses_the_same_force_on_players_and_shots_before_and_after_landing() {
        use crate::sim::spell::Origin;
        let run = |repulsion: bool, landed: bool| {
            let mut s = test_sim();
            let mut n = s.node_of(0, 0, 0).unwrap();
            let a = s.state.artificers[0].centre();
            let origin = |x| Origin {
                ray: 0,
                journey: 0,
                owner: 0,
                book: 0,
                slot: 0,
                x,
                y: a.y - 12,
                motion: (0, 0),
            };
            let mut events = vec![];
            let dir = (0, -crate::trig::Q14);
            s.launch(origin(a.x + 10), 0, &n, dir, 60, &mut events);
            n.vortex_radius = 88;
            n.vortex_strength = 96;
            n.repulsion = repulsion;
            n.duration = 300;
            let source = origin(a.x + 50);
            if landed {
                s.anchor_phenomenon(&n, source.x, source.y, 0);
                let mut replay = Sim::restore(s.tables.clone(), &s.snapshot()).unwrap();
                let marker = replay.active_phenomena().next().unwrap();
                assert_eq!((marker.repulsion, marker.total), (repulsion, 900));
                for _ in 0..10 {
                    s.tick(TickInput::default(), &mut events);
                    replay.tick(TickInput::default(), &mut events);
                }
                assert_eq!(s.state_hash(), replay.state_hash());
            } else {
                s.launch(source, 0, &n, dir, 60, &mut events);
                s.state.bodies[1].age = 7;
                s.step_bodies(&mut events);
            }
            (s.state.artificers[0].vx, s.state.bodies[0].vx)
        };
        for landed in [false, true] {
            let pull = run(false, landed);
            let push = run(true, landed);
            assert!(pull.0 > 0 && pull.1 > 0, "pull {pull:?}");
            assert!(push.0 < 0 && push.1 < 0, "push {push:?}");
        }
    }

    fn stub_mat(sim: &Sim, name: &str) -> MatId {
        let i = sim.tables.materials.iter().position(|m| m.name == name);
        MatId(u8::try_from(i.expect("stub material")).expect("id"))
    }

    /// The gas mask fields `sync_mask` derives from the cells.
    type Mask = (Vec<u8>, Vec<u8>, Vec<u16>, Vec<u16>);

    /// Per-tick state hash and gas mask of a scripted run that changes cells between mask syncs
    /// in every way the sim does: repeated stamps and ignitions in one tick, flag changes on the
    /// same material, explosions, sparks and gas. `full` forces a full resample on every sync;
    /// `drain` empties the render dirty list after every tick; `restore_at` round-trips a
    /// snapshot after that tick.
    fn mask_trail(
        w: u16,
        h: u16,
        full: bool,
        drain: bool,
        restore_at: Option<u32>,
    ) -> Vec<(u64, Mask)> {
        FULL_GAS_SYNC.with(|f| f.set(full));
        let mut sim = test_sim_sized(w, h);
        let [stone, wood, metal, gunpowder] =
            ["Stone", "Wood", "Metal", "Gunpowder"].map(|n| stub_mat(&sim, n));
        let cell = |mat| crate::Cell {
            mat,
            ..crate::Cell::AIR
        };
        let (cx, cy) = (i32::from(w) / 2, i32::from(h) / 2);
        for x in 40..w - 40 {
            sim.put(x, h - 20, cell(wood));
            sim.put(x, h - 30, cell(metal));
            if x % 7 == 0 {
                sim.put(x, h - 40, cell(gunpowder));
            }
        }
        sim.emit_gas(GasSpecies::Miasma, cx, cy, 4, 3000, 0);
        let mut out = Vec::new();
        let mut dirty = Vec::new();
        let mut trail = Vec::new();
        for tick in 0..48u32 {
            let k = i32::try_from(tick).expect("small");
            let x = u16::try_from(40 + (k * 37) % (i32::from(w) - 80)).expect("on grid");
            match tick % 4 {
                0 => {
                    // Several stamps in one tick, overlapping, plus an ignition.
                    for (dx, rule) in [
                        (
                            0,
                            StampRule::Fill {
                                mat: stone,
                                caster_team: None,
                            },
                        ),
                        (6, StampRule::Erase { power: 200 }),
                        (12, StampRule::Transmute { mat: wood }),
                        (
                            3,
                            StampRule::Fill {
                                mat: wood,
                                caster_team: None,
                            },
                        ),
                    ] {
                        sim.enqueue(Effect::Stamp {
                            shape: StampShape::Disc {
                                cx: i32::from(x) + dx,
                                cy: cy - 10,
                                r: 9,
                            },
                            rule,
                            salt: tick,
                        });
                    }
                    let mut c = cell(wood);
                    sim.apply_flag(
                        &sim.tables.clone(),
                        &mut c,
                        FlagOp::Set(CellFlags::BURNING),
                        u64::from(tick),
                    );
                    sim.put(x, h - 20, c);
                }
                1 => {
                    // The same material gains and loses a flag.
                    let mut c = sim.state.cells[sim.idx(x, h - 20)];
                    c.flags.insert(CellFlags::BURNING);
                    c.aux = 9;
                    sim.put(x, h - 20, c);
                    let mut m = cell(metal);
                    m.flags.insert(CellFlags::CHARGED);
                    m.aux = 5;
                    sim.put(x, h - 30, m);
                }
                2 => {
                    sim.enqueue(Effect::Explode {
                        x,
                        y: h - 40,
                        blast: 0,
                        impulse_pct: 100,
                        power_pct: 100,
                        share: (0, 1),
                        crater_pct: 100,
                        by: NO_SEAT,
                        chain: false,
                    });
                    sim.gas_on_explosion(i32::from(x), i32::from(h) - 40, 12, 0);
                    let c = sim.state.cells[sim.idx(x, h - 30)];
                    sim.put(
                        x,
                        h - 30,
                        crate::Cell {
                            flags: CellFlags::empty(),
                            ..c
                        },
                    );
                }
                _ => {
                    sim.gas_on_spark(i32::from(x), cy, 0);
                    sim.emit_gas(GasSpecies::Miasma, i32::from(x), cy + 20, 2, 1500, 0);
                }
            }
            // Gas in wall cells (a border cell and one over the bedrock floor) must be cleared
            // by the next sync even where no pixel changed.
            if let Some(g) = sim.state.gas.as_mut() {
                let floor = GasField::world_to_gas(cx, i32::from(h) - 4, w, h);
                for i in [
                    GasField::idx(0, 9),
                    GasField::idx(floor.0 as usize, floor.1 as usize),
                ] {
                    g.miasma[i] = 700;
                    g.vx[i] = 90;
                    g.owner[i] = 0;
                }
                g.mask_dirty |= tick % 3 == 0;
            }
            // The field sleeps out (as `step_gas` drops it) and a later emission makes a new one,
            // whose first sync must resample everything.
            if tick == 30 {
                sim.state.gas = None;
            }
            sim.tick(TickInput::default(), &mut out);
            out.clear();
            if drain {
                dirty.clear();
                sim.drain_render_dirty(&mut dirty);
            }
            if restore_at == Some(tick) {
                let bytes = sim.snapshot();
                sim = Sim::restore(sim.tables.clone(), &bytes).expect("restore");
            }
            let mask = sim.state.gas.as_ref().map_or_else(Default::default, |g| {
                (
                    g.solid.clone(),
                    g.hot.clone(),
                    g.flam_x.clone(),
                    g.flam_y.clone(),
                )
            });
            if tick == 40 {
                assert!(
                    sim.state.gas.is_some(),
                    "a later emission recreates the field"
                );
            }
            trail.push((sim.state_hash(), mask));
        }
        FULL_GAS_SYNC.with(|f| f.set(false));
        trail
    }

    #[test]
    fn incremental_gas_mask_matches_a_full_resample_every_tick() {
        // 512×288 has whole 8×8 coarse cells; the others are not multiples of 64×36.
        for (w, h) in [(512, 288), (500, 300), (700, 404)] {
            for restore_at in [None, Some(21)] {
                let reference = mask_trail(w, h, true, false, restore_at);
                SKIPPED_GAS_CELLS.with(|n| n.set(0));
                let incremental = mask_trail(w, h, false, false, restore_at);
                assert!(
                    SKIPPED_GAS_CELLS.with(core::cell::Cell::get) > 0,
                    "{w}x{h}: the incremental sync must skip unchanged cells"
                );
                for (t, (a, b)) in reference.iter().zip(&incremental).enumerate() {
                    assert_eq!(a, b, "{w}x{h} restore {restore_at:?}: tick {t} differs");
                }
                // Draining the render dirty list never changes what the gas mask sees.
                let drained = mask_trail(w, h, false, true, restore_at);
                assert_eq!(
                    incremental, drained,
                    "{w}x{h}: render dirty drain changed the run"
                );
            }
        }
    }

    /// Per tick: the state hash, and the gas field with its two density scratch buffers (whose
    /// border cells reach the live fields through the advection swaps).
    type AdvectionTick = (u64, Option<(GasField, Vec<u16>, Vec<u16>)>);

    /// A scripted run through every gas channel and the reactions between them: two fuels with
    /// different identities (Oil and Gunpowder, the stub's stand-ins for Brimstone and Oil),
    /// steam, heavy and buoyant vapor, neutral and cold plumes, ignition by hot cells and a
    /// spark, boiling over lava, gust, cryo, an arc, an explosion, and gas written into the
    /// field's outer ring. Channels empty out and refill, so skipped and
    /// computed passes alternate. `full` visits every cell; `restore_at` round-trips a snapshot.
    fn advection_trail(full: bool, restore_at: Option<u32>) -> Vec<AdvectionTick> {
        rows::VISIT_ALL.with(|f| f.set(full));
        let (w, h) = (512u16, 288u16);
        let mut sim = test_sim_sized(w, h);
        let [oil, gunpowder, water, ice, acid, lava, fire] =
            ["Oil", "Gunpowder", "Water", "Ice", "Acid", "Lava", "Fire"].map(|n| stub_mat(&sim, n));
        let form = |sim: &Sim, m: MatId| {
            let f = sim.tables.reactions.field.forms[usize::from(m.0)].expect("stub vapor form");
            (Vapor::from(f.channel), Infusion::from_form(f))
        };
        let cell = |mat| crate::Cell {
            mat,
            ..crate::Cell::AIR
        };
        let mut out = Vec::new();
        let mut trail = Vec::new();
        let cloud = |sim: &mut Sim, m: Option<MatId>, x: i32, y: i32, r: u8, amt: u16| {
            let (vapor, infusion) =
                m.map_or((Vapor::Neutral, Infusion::default()), |m| form(sim, m));
            sim.emit_cloud(vapor, x, y, r, amt, (0, infusion));
        };
        // A vortex keeps the field awake when the gas runs out, and still stirs the air.
        let mut vortex = plume_node(&sim);
        vortex.vortex_radius = 80;
        vortex.vortex_strength = 96;
        vortex.duration = 1000;
        sim.anchor_phenomenon(&vortex, 256, 150, 0);
        for tick in 0..420u32 {
            // A wall goes up through the wind, and comes down again.
            if tick == 40 || tick == 90 {
                let mat = if tick == 40 { "Stone" } else { "Air" };
                let mat = stub_mat(&sim, mat);
                for (x, y) in (300..316).flat_map(|x| (60..200).map(move |y| (x, y))) {
                    sim.put(x, y, cell(mat));
                }
            }
            match tick {
                400 => cloud(&mut sim, Some(oil), 200, 120, 3, 2600),
                0 => cloud(&mut sim, Some(water), 256, 100, 2, 2000),
                3 | 70 => {
                    cloud(&mut sim, Some(oil), 150, 150, 3, 2600);
                    cloud(&mut sim, Some(gunpowder), 360, 150, 3, 2600);
                }
                6 => {
                    cloud(&mut sim, Some(acid), 256, 200, 3, 3000);
                    cloud(&mut sim, Some(ice), 100, 80, 2, 2400);
                    cloud(&mut sim, None, 420, 90, 2, 2400);
                    sim.emit_gas(GasSpecies::Ether, 300, 220, 2, 2200, 0);
                }
                10 => {
                    for x in 230..290 {
                        sim.put(x, 250, cell(lava));
                    }
                    for x in 130..170 {
                        sim.put(x, 175, cell(fire));
                    }
                }
                14 => sim.gas_on_spark(360, 150, 0),
                18 => sim.gas_gust_jet(60, 140, 16384, 0, 300, 24, 600, 900),
                22 => sim.gas_impulse_radial(256, 150, 4, 500, 800, 600, 0),
                26 => {
                    sim.gas_on_cryo(100, 80, 30);
                    sim.gas_on_arc(256, 200, SeatId(0), false, &mut out);
                }
                30 => sim.gas_on_explosion(300, 150, 20, 0),
                _ => {}
            }
            // Outer-ring gas moves to the next field in the swap chain; a flame ring value
            // reaches Gust after Gust has emptied, through a swap with nothing to visit.
            if let Some(g) = sim.state.gas.as_mut() {
                if tick == 1 {
                    g.gust[GasField::idx(0, 5)] = 400;
                }
                if tick % 7 == 0 {
                    g.steam[GasField::idx(usize::from(GAS_W) - 1, 20)] = 350;
                    g.flame[GasField::idx(10, 0)] = 300;
                }
            }
            sim.tick(TickInput::default(), &mut out);
            out.clear();
            if restore_at == Some(tick) {
                let bytes = sim.snapshot();
                sim = Sim::restore(sim.tables.clone(), &bytes).expect("restore");
            }
            let gas = sim
                .state
                .gas
                .as_ref()
                .map(|g| (g.clone(), g.d_tmp.clone(), g.d2_tmp.clone()));
            trail.push((sim.state_hash(), gas));
        }
        rows::VISIT_ALL.with(|f| f.set(false));
        trail
    }

    #[test]
    fn the_sparse_solver_matches_visiting_every_cell() {
        for restore_at in [None, Some(33)] {
            let visited = || rows::VISITED.with(|n| n.replace(0));
            visited();
            let reference = advection_trail(true, restore_at);
            let all = visited();
            let fast = advection_trail(false, restore_at);
            let some = visited();
            assert!(some < all, "visited {some} cells of {all}");
            assert_eq!(reference.len(), fast.len(), "both runs cover every tick");
            for (t, (a, b)) in reference.iter().zip(&fast).enumerate() {
                assert_eq!(a, b, "restore {restore_at:?}: tick {t} differs");
            }
            // Coverage: each channel carries gas on some tick and is empty on
            // another tick while the field is still awake.
            let channels = |g: &GasField| g.channels().map(|c| c.iter().any(|&d| d != 0));
            let mut full_seen = [false; 7];
            let mut zero_seen = [false; 7];
            for (_, gas) in &fast {
                if let Some((g, _, _)) = gas {
                    for (k, live) in channels(g).into_iter().enumerate() {
                        full_seen[k] |= live;
                        zero_seen[k] |= !live;
                    }
                }
            }
            assert_eq!(full_seen, [true; 7], "every channel carries gas");
            assert_eq!(zero_seen, [true; 7], "every channel empties while awake");
            let settled = fast.iter().filter_map(|(_, gas)| gas.as_ref());
            let settled = settled
                .filter(|(g, _, _)| !channels(g).contains(&true))
                .count();
            assert!(settled > 20, "the vortex keeps {settled} empty ticks awake");
            // The two fuels keep their identities apart.
            let flavors: std::collections::BTreeSet<u8> = fast
                .iter()
                .filter_map(|(_, gas)| gas.as_ref())
                .flat_map(|(g, _, _)| g.snapshot(0).flavor)
                .collect();
            for m in ["Oil", "Gunpowder"] {
                let id = stub_mat(&test_sim_sized(64, 36), m).0;
                assert!(flavors.contains(&id), "{m} plume seen");
            }
        }
    }

    /// A cloud of what `name` makes, in the open middle of the map.
    fn puff(sim: &mut Sim, name: &str, (x, y): (i32, i32), amount: u16) {
        let m = sim.tables.materials.iter().position(|m| m.name == name);
        let form = sim.tables.reactions.field.form(MatId(m.unwrap() as u8));
        let infusion = Infusion::from_form(form.unwrap());
        let (w, h) = (sim.state.w, sim.state.h);
        let vapor = Vapor::from(form.unwrap().channel);
        let field = sim.ensure_gas();
        field.emit_species(vapor, x, y, w, h, 4, amount, (0, infusion));
    }

    fn named(sim: &Sim, name: &str) -> MatId {
        let m = sim.tables.materials.iter().position(|m| m.name == name);
        MatId(m.unwrap() as u8)
    }

    /// Steam and flame take over the cell and its contact effects, but not what the mist in it is.
    #[test]
    fn a_mist_keeps_its_element_under_steam_and_flame() {
        for other in ["Water", "Fire"] {
            let mut sim = test_sim();
            let acid = named(&sim, "Acid");
            let at = sim.state.artificers[0].centre();
            puff(&mut sim, "Acid", (at.x, at.y), 3_000);
            let mut restored = None;
            let mut hurt = Vec::new();
            for tick in 0..90 {
                if tick % 20 == 5 {
                    puff(&mut sim, other, (at.x, at.y), 4_000);
                    if let Some(copy) = &mut restored {
                        puff(copy, other, (at.x, at.y), 4_000);
                    }
                }
                let mut events = Vec::new();
                sim.tick(TickInput::default(), &mut events);
                hurt.extend(events.iter().filter_map(|e| match e {
                    SimEvent::Damage { kind, .. } => Some(*kind),
                    _ => None,
                }));
                let Some(g) = &sim.state.gas else { continue };
                for i in 0..GAS_N {
                    if g.brine[i] > 0 {
                        assert_eq!(g.effects.mist(i), acid, "{other}, tick {tick}, cell {i}");
                    }
                }
                let wet = sim.state.artificers[0].stains[StatusKind::Wet as usize];
                assert_eq!(wet, 0, "{other}, tick {tick}: acid mist is not water");
                // A copy from the middle goes on alike.
                if let Some(copy) = &mut restored {
                    copy.tick(TickInput::default(), &mut Vec::new());
                    assert_eq!(copy.state_hash(), sim.state_hash(), "{other}, tick {tick}");
                } else if tick == 30 {
                    restored = Some(Sim::restore(sim.tables.clone(), &sim.snapshot()).unwrap());
                }
            }
            assert!(!hurt.contains(&DamageKind::Choke), "{other}: {hurt:?}");
        }
    }

    /// Two mists flow into each other, then the same scene with left and right swapped, over a ground that
    /// leaves many cells with equal parts of both. Only the flow of the mist: the solver of the wind goes
    /// through its cells in an order.
    #[test]
    fn two_mists_that_meet_share_the_cells_alike_from_either_side() {
        let sim = test_sim();
        let (acid, charged) = (named(&sim, "Acid"), named(&sim, "Electricity"));
        let w = usize::from(GAS_W);
        let field = |mirrored: bool| {
            let mut g = GasField::new();
            g.effects.mists = vec![MatId::AIR; GAS_N];
            g.solid.fill(1);
            for gy in 1..usize::from(GAS_H) - 1 {
                for gx in 1..w - 1 {
                    let i = GasField::idx(if mirrored { w - 1 - gx } else { gx }, gy);
                    g.solid[i] = u8::from(gy == 20 && gx % 7 == 0);
                    if g.solid[i] != 0 {
                        continue;
                    }
                    // Half cells, so that parts are often equal, from beside the cell and from further off.
                    // None at the edge, where the flow is held inside the map by another part of a cell on the right.
                    let inside = (3..w - 3).contains(&gx);
                    let vx = i16::from(inside)
                        * [384, FX_ONE / 2, -384, 0, 77][(gx + 2 * gy) % 5] as i16;
                    g.vx[i] = if mirrored { -vx } else { vx };
                    g.vy[i] = [0, FX_ONE / 2, -FX_ONE / 2][(gx / 2 + gy) % 3] as i16;
                    // Into the empty columns only neighbours flow.
                    if gx % 9 == 4 {
                        continue;
                    }
                    g.brine[i] = [2_000, 2_000, 1_000][(gx / 3 + gy) % 3];
                    g.effects.mists[i] = [acid, charged][(gx / 2 + gy / 2) % 2];
                }
            }
            g
        };
        let (mut a, mut b) = (field(false), field(true));
        let all = [INNER; rows::H];
        let mut both = 0;
        for step in 0..6 {
            for g in [&mut a, &mut b] {
                for gy in 1..usize::from(GAS_H) - 1 {
                    let open = |gx: &usize| g.solid[GasField::idx(*gx, gy)] == 0;
                    g.flow.air[gy] = (0..w).filter(open).fold(0, |row, gx| row | 1 << gx);
                }
                g.advect_scalar_brine(&all);
            }
            for gy in 1..usize::from(GAS_H) - 1 {
                for gx in 1..w - 1 {
                    let (i, k) = (GasField::idx(gx, gy), GasField::idx(w - 1 - gx, gy));
                    assert_eq!(a.brine[i], b.brine[k], "step {step} at {gx}, {gy}");
                    assert_eq!(
                        a.effects.mists[i], b.effects.mists[k],
                        "step {step} at {gx}, {gy}"
                    );
                    let beside = a.effects.mists[i + 1];
                    both += u32::from(beside != MatId::AIR && a.effects.mists[i] != beside);
                }
            }
        }
        assert!(both > 100, "{both} borders");
    }

    #[test]
    fn of_equal_parts_a_cell_keeps_its_own_and_else_takes_the_lower_number() {
        let [a, b, c] = [3, 5, 9].map(MatId);
        let none = (MatId::AIR, 0);
        for turn in 0..5 {
            let of = |own, mut parts: [(MatId, i32); 5]| {
                parts.rotate_left(turn);
                let there = most_of(own, parts);
                parts.reverse();
                assert_eq!(most_of(own, parts), there, "from the other side");
                there
            };
            assert_eq!(of(b, [(b, 4), (a, 4), none, none, none]), b);
            assert_eq!(of(c, [(b, 4), (a, 4), none, none, none]), a);
            assert_eq!(of(b, [(b, 4), (a, 2), (a, 3), none, none]), a);
            assert_eq!(of(a, [(b, 4), (c, 3), (c, 1), (b, 1), none]), b);
            assert_eq!(of(c, [none; 5]), c);
        }
    }

    #[test]
    fn restore_refuses_a_mist_of_something_that_makes_none() {
        let mut sim = test_sim();
        puff(&mut sim, "Acid", (256, 140), 3_000);
        assert!(Sim::restore(sim.tables.clone(), &sim.snapshot()).is_ok());
        let i = GasField::idx(32, 17);
        for bad in ["Stone", "Water", "Fire", "Oil"].map(|n| named(&sim, n)) {
            sim.ensure_gas().effects.mists[i] = bad;
            assert!(Sim::restore(sim.tables.clone(), &sim.snapshot()).is_err());
        }
        sim.ensure_gas().effects.mists[i] = MatId(u8::MAX);
        assert!(Sim::restore(sim.tables.clone(), &sim.snapshot()).is_err());
        sim.ensure_gas().effects.mists[i] = MatId::AIR;
        assert!(Sim::restore(sim.tables.clone(), &sim.snapshot()).is_ok());
        sim.ensure_gas().effects.mists.pop();
        assert!(Sim::restore(sim.tables.clone(), &sim.snapshot()).is_err());
    }
}
