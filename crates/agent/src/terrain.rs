//! Terrain-manipulation and elemental chain-reaction analysis for the Tactical bot
//! (`Bot-Terrain-1`). Read-only, integer-only, deterministic, and data-driven from `sim::Tables`.

use sim::tables::{
    Behaviour, ConstructShape, DeliveryKind, MatTags, ModuleKind, ReactionEffect, StatMod,
    StatusKind,
};
use sim::{
    ArtificerView, Calamity, CellFlags, GAS_DENS_MAX, GasSnapshot, MatId, ModuleRef, Phase, Px,
    Sim, Spellbook, Tables,
};

use crate::MatchInfo;
use crate::aim::ShotParams;
use crate::world::{self, Danger, blocks, dist, feet, mat_at, top_left};

// Gas fluid hazard & synergy thresholds (mirroring `crates/sim/src/sim/gas.rs`).
pub(crate) const GAS_DENSE_MIASMA: u16 = 300;
pub(crate) const GAS_BRINE_CONDUCT: u16 = 350;
pub(crate) const GAS_DENSE_BRINE: u16 = 900;
pub(crate) const GAS_DENSE_FLAME: u16 = 900;
/// Maximum gas-cloud scan radius (world px) around an enemy for tactical combos.
const GAS_COMBO_RADIUS_PX: i32 = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GasSample {
    pub miasma: u16,
    pub brine: u16,
    pub flame: u16,
}

#[inline]
fn gas_idx(snap: &GasSnapshot, world_size: (u16, u16), wx: i32, wy: i32) -> Option<usize> {
    let (ww, wh) = world_size;
    if snap.w == 0 || snap.h == 0 || ww == 0 || wh == 0 {
        return None;
    }
    let gw = i32::from(snap.w);
    let gh = i32::from(snap.h);
    let gx = (wx * gw / i32::from(ww)).clamp(0, gw - 1) as usize;
    let gy = (wy * gh / i32::from(wh)).clamp(0, gh - 1) as usize;
    let idx = gy * (gw as usize) + gx;
    (idx < snap.miasma.len() && idx < snap.brine.len() && idx < snap.flame.len()).then_some(idx)
}

#[inline]
fn gas_cell_world_center(gx: usize, gy: usize, snap: &GasSnapshot, world_size: (u16, u16)) -> Px {
    let (ww, wh) = world_size;
    let gw = i32::from(snap.w.max(1));
    let gh = i32::from(snap.h.max(1));
    let ww_i = i32::from(ww.max(1));
    let wh_i = i32::from(wh.max(1));
    Px {
        x: ((gx as i32 * 2 + 1) * ww_i / (gw * 2)).clamp(0, ww_i - 1),
        y: ((gy as i32 * 2 + 1) * wh_i / (gh * 2)).clamp(0, wh_i - 1),
    }
}

/// Samples peak `miasma`/`brine`/`flame` across an artificer's head, centre, and feet
/// (mirroring `Sim::step_gas`).
pub(crate) fn gas_at_artificer(
    snap: &GasSnapshot,
    world_size: (u16, u16),
    w: &ArtificerView,
) -> GasSample {
    let (_, py) = top_left(w);
    let feet_y = (py + world::H - 1).min(i32::from(world_size.1).saturating_sub(1));
    let mut out = GasSample::default();
    for wy in [py, w.pos.y, feet_y] {
        if let Some(i) = gas_idx(snap, world_size, w.pos.x, wy) {
            out.miasma = out.miasma.max(snap.miasma[i].min(GAS_DENS_MAX));
            out.brine = out.brine.max(snap.brine[i].min(GAS_DENS_MAX));
            out.flame = out.flame.max(snap.flame[i].min(GAS_DENS_MAX));
        }
    }
    out
}

/// Returns `true` when `w` is standing in dense damaging `Flame` or `Brine` gas.
pub(crate) fn dense_gas_hazard_at(sim: &Sim, w: &ArtificerView) -> bool {
    let Some(snap) = sim.gas_snapshot() else {
        return false;
    };
    let gs = gas_at_artificer(&snap, sim.size(), w);
    gs.flame >= GAS_DENSE_FLAME || gs.brine >= GAS_DENSE_BRINE
}

/// Finds `(peak_density, nearest_world_px)` for cells in `field` at or above `threshold`
/// whose world centre lies within `radius_px` of `pos`. Bounded O(1) coarse-grid window.
fn gas_cloud_near(
    snap: &GasSnapshot,
    world_size: (u16, u16),
    pos: Px,
    radius_px: i32,
    field: &[u16],
    threshold: u16,
) -> Option<(u16, Px)> {
    let (ww, wh) = world_size;
    if snap.w == 0 || snap.h == 0 || ww == 0 || wh == 0 {
        return None;
    }
    let gw = i32::from(snap.w);
    let gh = i32::from(snap.h);
    let expected = (gw as usize) * (gh as usize);
    if field.len() < expected {
        return None;
    }
    let gx0 = ((pos.x - radius_px) * gw / i32::from(ww)).clamp(0, gw - 1) as usize;
    let gx1 = ((pos.x + radius_px) * gw / i32::from(ww)).clamp(0, gw - 1) as usize;
    let gy0 = ((pos.y - radius_px) * gh / i32::from(wh)).clamp(0, gh - 1) as usize;
    let gy1 = ((pos.y + radius_px) * gh / i32::from(wh)).clamp(0, gh - 1) as usize;
    let mut peak = 0u16;
    let mut best: Option<(i32, Px)> = None;
    for gy in gy0..=gy1 {
        let row = gy * (gw as usize);
        for gx in gx0..=gx1 {
            let d_val = field[row + gx].min(GAS_DENS_MAX);
            if d_val < threshold {
                continue;
            }
            let pt = gas_cell_world_center(gx, gy, snap, world_size);
            let d = dist(pt.x - pos.x, pt.y - pos.y);
            if d > radius_px {
                continue;
            }
            peak = peak.max(d_val);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, pt));
            }
        }
    }
    best.map(|(_, pt)| (peak, pt))
}

/// Returns `true` if a `lightning_arc` ray passes through or ends in a conductive `Brine` cell
/// within `115 px` of `foe_pos` (mirroring `Sim::gas_on_arc`).
fn arc_touches_brine_near_foe(
    snap: &GasSnapshot,
    world_size: (u16, u16),
    path: &[Px],
    end: Px,
    foe_pos: Px,
) -> bool {
    let touches = |p: Px| -> bool {
        if dist(p.x - foe_pos.x, p.y - foe_pos.y) > 115 {
            return false;
        }
        gas_idx(snap, world_size, p.x, p.y).is_some_and(|i| snap.brine[i] >= GAS_BRINE_CONDUCT)
    };
    touches(end) || path.iter().step_by(4).copied().any(touches)
}

// Bitflags for precomputed material roles (derived from `Tables`, zero hardcoded IDs).
const R_FLAMMABLE_SOLID: u32 = 1 << 0;
const R_FLAMMABLE_LIQUID: u32 = 1 << 1;
const R_FLAMMABLE_POWDER: u32 = 1 << 2;
const R_EXPLOSIVE: u32 = 1 << 3;
const R_FLASH_GAS: u32 = 1 << 4;
const R_CONDUCTIVE: u32 = 1 << 5;
const R_CORROSIVE: u32 = 1 << 6;
const R_CORRODIBLE: u32 = 1 << 7;
const R_MELTABLE: u32 = 1 << 8;
const R_IGNITER: u32 = 1 << 9;
const R_LAVA: u32 = 1 << 10;
const R_WATER: u32 = 1 << 11;
const R_SLIME: u32 = 1 << 12;
const R_FLUX: u32 = 1 << 13;
const R_ANCHOR: u32 = 1 << 14;
const R_SOFT: u32 = 1 << 15;
const R_SOLID: u32 = 1 << 16;
const R_BOUNCY: u32 = 1 << 17;
const R_HAZARD: u32 = 1 << 18;
const R_SHATTERABLE: u32 = 1 << 19;

/// Precomputed per-material tactical role flags, indexed by `MatId.0`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MaterialRoles {
    flags: [u32; 256],
    hardness: [u8; 256],
}

impl MaterialRoles {
    pub(crate) fn from_tables(t: &Tables) -> MaterialRoles {
        let mut flags = [0u32; 256];
        let mut hardness = [255u8; 256];
        let burning_as = t.flags.burning_as;
        let charged_as = t.flags.charged_as;

        // First pass: tag, phase, burn, stain, and gas/slime reaction checks.
        for (i, p) in t.materials.iter().enumerate() {
            if i >= 256 {
                break;
            }
            let m = MatId(i as u8);
            let mut f = 0u32;
            hardness[i] = p.hardness;
            if p.phase == Phase::Solid {
                f |= R_SOLID;
                if p.hardness < u8::MAX && p.rubble.is_some() {
                    f |= R_SHATTERABLE;
                }
            }
            if p.phase == Phase::Solid && p.tags.contains(MatTags::FLAMMABLE) {
                f |= R_FLAMMABLE_SOLID;
            }
            if p.phase == Phase::Liquid && p.tags.contains(MatTags::FLAMMABLE) {
                f |= R_FLAMMABLE_LIQUID;
            }
            if p.phase == Phase::Powder && p.burn.is_some() {
                f |= R_FLAMMABLE_POWDER;
            }
            if p.tags.contains(MatTags::EXPLOSIVE) {
                f |= R_EXPLOSIVE;
            }
            if p.phase == Phase::Gas && m != MatId::AIR {
                let flash = [burning_as, charged_as].into_iter().any(|trig| {
                    trig != MatId::AIR
                        && (matches!(
                            t.reactions.get(m, trig).and_then(|r| r.effect),
                            Some(ReactionEffect::FlashFill { .. })
                        ) || matches!(
                            t.reactions.get(trig, m).and_then(|r| r.effect),
                            Some(ReactionEffect::FlashFill { .. })
                        ))
                });
                if flash {
                    f |= R_FLASH_GAS;
                }
            }
            if p.tags.contains(MatTags::CONDUCTIVE) {
                f |= R_CONDUCTIVE;
            }
            if p.tags.contains(MatTags::CORROSIVE) {
                f |= R_CORROSIVE;
            }
            if p.tags.contains(MatTags::CORRODIBLE) {
                f |= R_CORRODIBLE;
            }
            if p.tags.contains(MatTags::MELTABLE) {
                f |= R_MELTABLE;
            }
            if p.tags.contains(MatTags::IGNITER) {
                f |= R_IGNITER;
            }
            if p.phase == Phase::Liquid && p.tags.contains(MatTags::IGNITER | MatTags::HAZARD) {
                f |= R_LAVA;
            }
            if p.stain.is_some_and(|s| s.kind == StatusKind::Wet) {
                f |= R_WATER;
            }
            if p.phase == Phase::Liquid
                && charged_as != MatId::AIR
                && matches!(
                    t.reactions.get(m, charged_as).and_then(|r| r.effect),
                    Some(ReactionEffect::Explode { .. })
                )
            {
                f |= R_SLIME;
            }
            if p.tags.contains(MatTags::ANCHOR) {
                f |= R_ANCHOR;
            }
            if p.tags.contains(MatTags::SOFT) {
                f |= R_SOFT;
            }
            if p.tags.contains(MatTags::BOUNCY) {
                f |= R_BOUNCY;
            }
            if p.tags.contains(MatTags::HAZARD) || p.contact_damage.is_some() {
                f |= R_HAZARD;
            }
            flags[i] = f;
        }

        // Second pass: identify ArcaneFlux (any non-slime liquid that detonates Slime).
        for i in 0..t.materials.len().min(256) {
            if t.materials[i].phase != Phase::Liquid || (flags[i] & R_SLIME) != 0 {
                continue;
            }
            let b = MatId(i as u8);
            let detonates_slime = (0..t.materials.len().min(256)).any(|j| {
                (flags[j] & R_SLIME) != 0
                    && matches!(
                        t.reactions.get(MatId(j as u8), b).and_then(|r| r.effect),
                        Some(ReactionEffect::Explode { .. })
                    )
            });
            if detonates_slime {
                flags[i] |= R_FLUX;
            }
        }

        MaterialRoles { flags, hardness }
    }

    #[inline]
    fn has(&self, m: MatId, bit: u32) -> bool {
        (self.flags[usize::from(m.0)] & bit) != 0
    }

    #[inline]
    pub(crate) fn hardness(&self, m: MatId) -> u8 {
        self.hardness[usize::from(m.0)]
    }

    #[inline]
    pub(crate) fn flammable_solid(&self, m: MatId) -> bool {
        self.has(m, R_FLAMMABLE_SOLID)
    }

    #[inline]
    pub(crate) fn flammable_liquid(&self, m: MatId) -> bool {
        self.has(m, R_FLAMMABLE_LIQUID)
    }

    #[inline]
    pub(crate) fn flammable_powder(&self, m: MatId) -> bool {
        self.has(m, R_FLAMMABLE_POWDER)
    }

    #[inline]
    pub(crate) fn explosive(&self, m: MatId) -> bool {
        self.has(m, R_EXPLOSIVE)
    }

    #[inline]
    pub(crate) fn flash_gas(&self, m: MatId) -> bool {
        self.has(m, R_FLASH_GAS)
    }

    #[inline]
    pub(crate) fn conductive(&self, m: MatId) -> bool {
        self.has(m, R_CONDUCTIVE)
    }

    #[inline]
    pub(crate) fn corrosive(&self, m: MatId) -> bool {
        self.has(m, R_CORROSIVE)
    }

    #[inline]
    pub(crate) fn corrodible(&self, m: MatId) -> bool {
        self.has(m, R_CORRODIBLE)
    }

    #[inline]
    pub(crate) fn meltable(&self, m: MatId) -> bool {
        self.has(m, R_MELTABLE)
    }

    #[inline]
    pub(crate) fn igniter(&self, m: MatId) -> bool {
        self.has(m, R_IGNITER)
    }

    #[inline]
    pub(crate) fn lava(&self, m: MatId) -> bool {
        self.has(m, R_LAVA)
    }

    #[inline]
    pub(crate) fn water(&self, m: MatId) -> bool {
        self.has(m, R_WATER)
    }

    #[inline]
    pub(crate) fn slime(&self, m: MatId) -> bool {
        self.has(m, R_SLIME)
    }

    #[inline]
    pub(crate) fn flux(&self, m: MatId) -> bool {
        self.has(m, R_FLUX)
    }

    #[inline]
    pub(crate) fn anchor(&self, m: MatId) -> bool {
        self.has(m, R_ANCHOR)
    }

    #[inline]
    pub(crate) fn soft(&self, m: MatId) -> bool {
        self.has(m, R_SOFT)
    }

    #[inline]
    pub(crate) fn solid(&self, m: MatId) -> bool {
        self.has(m, R_SOLID)
    }

    #[inline]
    pub(crate) fn bouncy(&self, m: MatId) -> bool {
        self.has(m, R_BOUNCY)
    }

    #[inline]
    pub(crate) fn hazard(&self, m: MatId) -> bool {
        self.has(m, R_HAZARD)
    }

    #[inline]
    pub(crate) fn shatterable(&self, m: MatId) -> bool {
        self.has(m, R_SHATTERABLE)
    }
}

/// Tactical capabilities of a single spell across all its stages (root + trigger payloads).
#[derive(Clone, Copy, Debug)]
pub(crate) struct SpellProfile {
    pub slot: u8,
    pub shot: ShotParams,
    pub is_ultimate: bool,
    /// Instant deliveries (`Arc`, `Drill`, `Brush`, `Construct(Bridge)`) ignore `power`, so one
    /// power suffices.
    pub is_instant: bool,
    pub is_mine: bool,
    /// Lies in wait: some stage has When Near.
    pub waits: bool,
    pub is_pillar: bool,
    pub is_boulder: bool,
    pub is_dome: bool,
    pub is_bridge: bool,
    pub is_fault: bool,
    pub is_paint: bool,
    /// Multi-stage combo spell (contains a Trigger + follow-up Delivery).
    pub is_self_combo: bool,
    pub has_burrow: bool,
    pub burrow_power: u8,
    pub vortex_radius: u16,
    pub shatters_terrain: bool,
    pub max_shatter_power: u8,
    pub drill_power: u8,
    pub max_blast_power: u8,
    pub max_blast_radius: u16,
    pub total_cells: u16,
    pub fire_igniter: bool,
    pub electric: bool,
    pub corrosive: bool,
    pub carves_soft: bool,
    pub high_knockback: bool,
    pub cryo: bool,
    pub places_oil: bool,
    pub places_water: bool,
    pub places_gunpowder: bool,
    pub places_lava: bool,
    pub places_gas: bool,
    pub places_flux: bool,
    pub places_brimstone: bool,
    pub places_slime: bool,
    pub places_bouncy: bool,
    pub places_hazard: bool,
    pub places_solid: bool,
}

impl SpellProfile {
    pub(crate) fn of_spell(
        t: &Tables,
        roles: &MaterialRoles,
        slot: u8,
        spell: &[ModuleRef],
    ) -> Option<SpellProfile> {
        let shot = ShotParams::of_spell(t, spell)?;
        let is_ultimate = sim::legacy_ultimate(t, spell);
        let is_instant = matches!(
            shot.kind,
            DeliveryKind::Arc
                | DeliveryKind::Drill
                | DeliveryKind::Brush
                | DeliveryKind::Construct(ConstructShape::Bridge)
        );
        let is_mine = shot.kind == DeliveryKind::Mine;
        let is_pillar = shot.kind == DeliveryKind::Construct(ConstructShape::Pillar);
        let is_boulder = shot.kind == DeliveryKind::Construct(ConstructShape::Boulder);
        let is_dome = shot.kind == DeliveryKind::Construct(ConstructShape::Dome);
        let is_bridge = shot.kind == DeliveryKind::Construct(ConstructShape::Bridge);
        let is_fault = shot.kind == DeliveryKind::Fault;
        let is_paint = shot.kind == DeliveryKind::Paint;
        let max_blast_radius = shot.blast_radius.unwrap_or(0);

        let mut stages = 0u8;
        let mut waits = false;
        let mut has_burrow = false;
        let mut burrow_power = 0u8;
        let mut vortex_radius = 0u16;
        let mut shatters_terrain = false;
        let mut max_shatter_power = 0u8;
        let mut drill_power = 0u8;
        let mut max_blast_power = 0u8;
        let mut max_blast_impulse = 0i32;
        let mut max_mod_impulse = 0i32;
        let mut max_impulse_pct = 100u16;
        let mut total_cells = 0u16;
        let mut fire_igniter = false;
        let mut electric = false;
        let mut corrosive = false;
        let mut carves_soft = false;
        let mut cryo = false;
        let mut places_oil = false;
        let mut places_water = false;
        let mut places_gunpowder = false;
        let mut places_lava = false;
        let mut places_gas = false;
        let mut places_flux = false;
        let mut places_brimstone = false;
        let mut places_slime = false;
        let mut places_bouncy = false;
        let mut places_hazard = false;
        let mut places_solid = false;

        for ((mref, target), active) in spell
            .iter()
            .zip(sim::rune_targets(t, spell))
            .zip(sim::rune_activity(t, spell))
        {
            if !active {
                continue;
            }
            let Some(m) = t.modules.get(usize::from(mref.module)) else {
                continue;
            };
            // Stencil bytes share the material parameter on the wire.
            // Only actual materials should affect the planner's hazard model.
            match m.id.as_str() {
                "stamp_row" => continue,
                "lightning" => electric = true,
                "when_near" => waits = true,
                "trail"
                    if !spell
                        .iter()
                        .zip(sim::rune_targets(t, spell))
                        .any(|(r, owner)| {
                            owner == target
                                && t.modules
                                    .get(usize::from(r.module))
                                    .is_some_and(|p| p.id == "element")
                        }) =>
                {
                    fire_igniter = true
                }
                "dig" => {
                    carves_soft = true;
                    let owner = target
                        .and_then(|i| spell.get(usize::from(i)))
                        .and_then(|r| t.modules.get(usize::from(r.module)));
                    match owner.map(|m| m.id.as_str()) {
                        Some("ball") => {
                            has_burrow = true;
                            burrow_power = burrow_power.max(130);
                        }
                        Some("line") => drill_power = drill_power.max(130),
                        _ => {}
                    }
                }
                "gas" | "miasma" | "steam" | "brine" | "aether" => places_gas = true,
                "explosive" => {
                    if let Some(bp) = shot.blast.and_then(|b| t.blasts.get(usize::from(b))) {
                        max_blast_power = max_blast_power.max(bp.power);
                        max_blast_impulse = max_blast_impulse.max(bp.impulse);
                        fire_igniter |= bp.ignite_pct > 0;
                    }
                }
                _ => {}
            }
            if let Some(mat) = mref.material {
                if m.id == "element" {
                    electric |= mat == t.flags.charged_as;
                    cryo |= t.mat(mat).is_some_and(|m| m.name == "Ice");
                }
                if roles.igniter(mat) || roles.flammable_powder(mat) {
                    fire_igniter = true;
                }
                if roles.corrosive(mat) {
                    corrosive = true;
                }
                if roles.flammable_liquid(mat) {
                    places_oil = true;
                }
                if roles.water(mat) {
                    places_water = true;
                }
                if roles.explosive(mat) {
                    places_gunpowder = true;
                }
                if roles.lava(mat) {
                    places_lava = true;
                    fire_igniter = true;
                }
                if roles.flash_gas(mat) {
                    places_gas = true;
                }
                if roles.flux(mat) {
                    places_flux = true;
                }
                if roles.flammable_powder(mat) {
                    places_brimstone = true;
                }
                if roles.slime(mat) {
                    places_slime = true;
                }
                if roles.bouncy(mat) {
                    places_bouncy = true;
                }
                if roles.hazard(mat) {
                    places_hazard = true;
                }
                if roles.solid(mat) {
                    places_solid = true;
                }
            }
            for md in &m.mods {
                if let StatMod::ImpulsePct(p) = *md {
                    max_impulse_pct = max_impulse_pct.max(p);
                }
            }
            for b in &m.behaviours {
                match *b {
                    Behaviour::Cryo => cryo = true,
                    Behaviour::Dig => carves_soft = true,
                    Behaviour::Burrow { power, .. } => {
                        has_burrow = true;
                        burrow_power = burrow_power.max(power);
                        carves_soft = true;
                    }
                    Behaviour::Vortex { radius, .. } => {
                        vortex_radius = vortex_radius.max(radius);
                    }
                    _ => {}
                }
            }
            if let ModuleKind::Delivery(kind) = m.kind {
                stages = stages.saturating_add(1);
                total_cells = total_cells.saturating_add(m.stats.cells);
                max_mod_impulse = max_mod_impulse.max(m.stats.impulse);
                if let Some((em, _)) = m.stats.edge_spawn
                    && roles.igniter(em)
                {
                    fire_igniter = true;
                }
                match kind {
                    DeliveryKind::Bolt => fire_igniter = true,
                    DeliveryKind::Arc => electric = true,
                    DeliveryKind::Drill if m.id != "line" => {
                        carves_soft = true;
                        let p = if m.stats.power > 0 {
                            m.stats.power
                        } else {
                            130
                        };
                        drill_power = drill_power.max(p);
                    }
                    DeliveryKind::Saw => carves_soft = true,
                    DeliveryKind::Fault => {
                        shatters_terrain = true;
                        max_shatter_power = max_shatter_power.max(m.stats.power);
                    }
                    _ => {}
                }
                if let Some(bi) = m.stats.blast
                    && let Some(bp) = t.blasts.get(usize::from(bi))
                {
                    max_blast_power = max_blast_power.max(bp.power);
                    max_blast_impulse = max_blast_impulse.max(bp.impulse);
                    if bp.shatter {
                        shatters_terrain = true;
                        max_shatter_power = max_shatter_power.max(bp.power);
                    }
                    if bp.ignite_pct > 0 || bp.halo_spawn.is_some_and(|(hm, _)| roles.igniter(hm)) {
                        fire_igniter = true;
                    }
                }
            }
        }

        let high_knockback = max_impulse_pct > 120
            || electric
            || max_blast_impulse >= 4 * 256
            || max_mod_impulse >= 4 * 256;

        Some(SpellProfile {
            slot,
            shot,
            is_ultimate,
            is_instant,
            is_mine,
            waits,
            is_pillar,
            is_boulder,
            is_dome,
            is_bridge,
            is_fault,
            is_paint,
            is_self_combo: stages >= 2,
            has_burrow,
            burrow_power,
            vortex_radius,
            shatters_terrain,
            max_shatter_power,
            drill_power,
            max_blast_power,
            max_blast_radius,
            total_cells,
            fire_igniter,
            electric,
            corrosive,
            carves_soft,
            high_knockback,
            cryo,
            places_oil,
            places_water,
            places_gunpowder,
            places_lava,
            places_gas,
            places_flux,
            places_brimstone,
            places_slime,
            places_bouncy,
            places_hazard,
            places_solid,
        })
    }
}

/// Capabilities across an artificer's entire spellbook (including spells currently on cooldown),
/// used to value setup spells like Oil Pitcher or Rainmaker.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct BookCapabilities {
    pub has_fire_igniter: bool,
    pub has_electric: bool,
}

impl BookCapabilities {
    pub(crate) fn of_book(t: &Tables, roles: &MaterialRoles, book: &Spellbook) -> BookCapabilities {
        let mut caps = BookCapabilities::default();
        for slot in 0..sim::SLOTS as u8 {
            if let Some((spell, _)) = book.slot(slot)
                && let Some(p) = SpellProfile::of_spell(t, roles, slot, &spell.0)
            {
                caps.has_fire_igniter |= p.fire_igniter;
                caps.has_electric |= p.electric;
            }
        }
        caps
    }
}

/// Structural assessment of the footing directly beneath an artificer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FootingReport {
    /// Thickness of blocking floor under feet (0 = airborne, 255 = anchor/thick).
    pub thickness: i32,
    pub hardness: u8,
    pub flammable: bool,
    pub meltable: bool,
    pub corrodible: bool,
    pub soft: bool,
    pub shatterable: bool,
    pub burning_underfoot: bool,
    pub drop_severity: i32,
    /// `0..=120`: how rewarding it is to carve/burn/melt/corrode/shatter this footing.
    pub undercut_value: i32,
}

fn scan_column_footing(
    sim: &Sim,
    roles: &MaterialRoles,
    x: i32,
    feet_y: i32,
) -> (i32, Option<MatId>, bool, bool, i32) {
    let (gw, gh) = sim.size();
    if x < 0 || x >= i32::from(gw) {
        return (255, None, true, false, 0);
    }
    let cells = sim.cells();
    let w_usize = usize::from(gw);

    // Find top of footing within 4 px below feet (handles uneven steps).
    let Some(top_y) = (feet_y + 1..=feet_y + 4).find(|&y| blocks(sim, x, y)) else {
        // Already open air under this column: scan drop straight down.
        let sev = scan_drop_below(sim, roles, x, feet_y + 1, i32::from(gh));
        return (0, None, false, false, sev);
    };

    let top_mat = mat_at(sim, x, top_y);
    let mut thick = 0i32;
    let mut anchor = false;
    let mut burning = false;
    let max_thick = 48;
    for d in 0..max_thick {
        let y = top_y + d;
        let Some(m) = mat_at(sim, x, y) else {
            break;
        };
        if !blocks(sim, x, y) {
            break;
        }
        thick += 1;
        if roles.anchor(m) {
            anchor = true;
        }
        if d < 10 {
            let idx = (y as usize) * w_usize + x as usize;
            if cells[idx].flags.contains(CellFlags::BURNING) {
                burning = true;
            }
        }
    }

    if anchor || thick >= max_thick {
        return (
            if anchor { 255 } else { thick },
            top_mat,
            anchor,
            burning,
            0,
        );
    }

    let sev = scan_drop_below(sim, roles, x, top_y + thick, i32::from(gh));
    (thick, top_mat, false, burning, sev)
}

fn scan_drop_below(sim: &Sim, roles: &MaterialRoles, x: i32, start_y: i32, gh: i32) -> i32 {
    let max_scan = 160;
    for d in 0..max_scan {
        let y = start_y + d;
        if y >= gh {
            return 100;
        }
        let Some(m) = mat_at(sim, x, y) else {
            return 100;
        };
        if roles.lava(m) {
            return 95;
        }
        if roles.corrosive(m) {
            return 75;
        }
        if roles.igniter(m) {
            return 60;
        }
        if roles.flammable_liquid(m) {
            return 45;
        }
        if roles.water(m) {
            return 35;
        }
        if blocks(sim, x, y) {
            if d >= 65 {
                return 55;
            }
            if d >= 24 {
                return 25;
            }
            return 0;
        }
    }
    // Very deep drop (>160 px) without hitting ground.
    65
}

/// Analyzes the terrain directly underneath an artificer's feet.
pub(crate) fn analyze_footing(
    sim: &Sim,
    roles: &MaterialRoles,
    w: &ArtificerView,
) -> FootingReport {
    let f = feet(w);
    let cols = [
        scan_column_footing(sim, roles, f.x - 3, f.y),
        scan_column_footing(sim, roles, f.x, f.y),
        scan_column_footing(sim, roles, f.x + 3, f.y),
    ];

    let mat = cols[1].1.or(cols[0].1).or(cols[2].1);
    let burning_underfoot = cols.iter().any(|c| c.3);
    let all_anchor = cols.iter().all(|c| c.2);

    // Median of solid thicknesses (ignoring 0s unless all are 0).
    let mut non_zero = [0i32; 3];
    let mut nz_len = 0usize;
    for c in &cols {
        if c.0 > 0 {
            non_zero[nz_len] = c.0;
            nz_len += 1;
        }
    }
    let thickness = if all_anchor {
        255
    } else if nz_len == 0 {
        0
    } else {
        non_zero[..nz_len].sort_unstable();
        non_zero[nz_len / 2]
    };

    let max_sev = cols.iter().map(|c| c.4).max().unwrap_or(0);
    let vulnerable_cols = cols.iter().filter(|c| c.4 > 0).count() as i32;
    let drop_severity = if vulnerable_cols == 0 {
        0
    } else if vulnerable_cols == 1 {
        max_sev * 75 / 100
    } else {
        max_sev
    };

    let (hardness, flammable, meltable, corrodible, soft, shatterable) = match mat {
        Some(m) => (
            roles.hardness(m),
            roles.flammable_solid(m),
            roles.meltable(m),
            roles.corrodible(m),
            roles.soft(m),
            roles.shatterable(m),
        ),
        None => (255, false, false, false, false, false),
    };

    let undercut_value = if all_anchor || thickness == 0 || hardness == 255 || drop_severity == 0 {
        0
    } else {
        let mult = if thickness <= 8 {
            120
        } else if thickness <= 16 {
            100
        } else if thickness <= 24 {
            75
        } else if thickness <= 36 {
            45
        } else if thickness <= 46 {
            30
        } else {
            0
        };
        let fragile_bonus = if flammable || meltable || soft { 15 } else { 0 };
        ((drop_severity * mult / 100) + fragile_bonus).clamp(0, 120)
    };

    FootingReport {
        thickness,
        hardness,
        flammable,
        meltable,
        corrodible,
        soft,
        shatterable,
        burning_underfoot,
        drop_severity,
        undercut_value,
    }
}

/// Severity (`0..=100`) of a ledge/hazard drop within 48 px horizontally in `dir` (`-1` or `+1`).
fn ledge_hazard(sim: &Sim, roles: &MaterialRoles, w: &ArtificerView, dir: i32) -> i32 {
    let (gw, gh) = sim.size();
    let f = feet(w);
    let mut best = 0i32;
    for step in 1..=11 {
        let dx = step * 4;
        let x = f.x + dir * dx;
        if x < 0 || x >= i32::from(gw) {
            break;
        }
        // A solid wall rising >= 10 px above feet blocks knockback from pushing off this side.
        let wall = (f.y - 10..=f.y - 2).all(|y| blocks(sim, x, y));
        if wall {
            break;
        }
        // Check if this column drops off below feet.
        if !(f.y - 2..=f.y + 8).any(|y| blocks(sim, x, y)) {
            let sev = scan_drop_below(sim, roles, x, f.y + 4, i32::from(gh));
            if sev > 0 {
                let adj = sev * (108 - dx).max(40) / 100;
                best = best.max(adj.min(100));
            }
        }
    }
    best
}

/// Precomputed terrain & elemental tactical intel for one living enemy.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EnemyIntel {
    pub view: ArtificerView,
    pub footing: FootingReport,
    pub ledge_left: i32,
    pub ledge_right: i32,
    pub oiled: bool,
    pub wet: bool,
    pub slimed: bool,
    pub on_conductive: bool,
    pub gunpowder: Option<(i32, Px)>,
    pub oil: Option<(i32, Px)>,
    pub toxic_gas: Option<(i32, Px)>,
    pub brimstone: Option<(i32, Px)>,
    pub slime: Option<(i32, Px)>,
    pub conductive_near: Option<Px>,
    pub miasma_cloud: Option<(u16, Px)>,
    pub brine_cloud: Option<(u16, Px)>,
}

/// Precomputed battlefield intel for one planning position.
#[derive(Clone, Debug)]
pub(crate) struct TacticalIntel {
    pub roles: MaterialRoles,
    pub book_caps: BookCapabilities,
    pub enemies: Vec<EnemyIntel>,
    pub gas: Option<GasSnapshot>,
}

fn update_cluster(slot: &mut Option<(i32, Px)>, best_d: &mut i32, p: Px, ref_p: Px) {
    let d = dist(p.x - ref_p.x, p.y - ref_p.y);
    match slot {
        Some((cnt, best_p)) => {
            *cnt += 1;
            if d < *best_d {
                *best_d = d;
                *best_p = p;
            }
        }
        None => {
            *best_d = d;
            *slot = Some((1, p));
        }
    }
}

pub(crate) fn analyze_enemy(
    sim: &Sim,
    roles: &MaterialRoles,
    gas: Option<&GasSnapshot>,
    w: &ArtificerView,
) -> EnemyIntel {
    let footing = analyze_footing(sim, roles, w);
    let ledge_left = ledge_hazard(sim, roles, w, -1);
    let ledge_right = ledge_hazard(sim, roles, w, 1);

    let oiled = w.stains[StatusKind::Oiled as usize] >= 25;
    let wet = w.stains[StatusKind::Wet as usize] >= 25;
    let slimed = w.stains[StatusKind::Slimed as usize] >= 25;

    // Check conductive contact within 6 px of hitbox (Metal catwalk or Water puddle).
    let (px, py) = top_left(w);
    let mut on_conductive = w.standing_on.is_some_and(|m| roles.conductive(m));
    if !on_conductive {
        'cond: for y in (py - 4..=py + world::H + 5).step_by(2) {
            for x in (px - 5..=px + world::W + 5).step_by(2) {
                if mat_at(sim, x, y).is_some_and(|m| roles.conductive(m)) {
                    on_conductive = true;
                    break 'cond;
                }
            }
        }
    }

    let mut gunpowder = None;
    let mut oil = None;
    let mut toxic_gas = None;
    let mut brimstone = None;
    let mut slime = None;
    let mut conductive_near = None;
    let (mut d_gp, mut d_oil, mut d_gas, mut d_brim, mut d_slime, mut d_cond) =
        (i32::MAX, i32::MAX, i32::MAX, i32::MAX, i32::MAX, i32::MAX);

    let cx = w.pos.x;
    let cy = w.pos.y;
    let mut dy = -27;
    while dy <= 27 {
        let y = cy + dy;
        let mut dx = -36;
        while dx <= 36 {
            let x = cx + dx;
            if let Some(m) = mat_at(sim, x, y)
                && m != MatId::AIR
            {
                let pt = Px { x, y };
                if roles.explosive(m) {
                    update_cluster(&mut gunpowder, &mut d_gp, pt, w.pos);
                } else if roles.flammable_liquid(m) {
                    update_cluster(&mut oil, &mut d_oil, pt, w.pos);
                } else if roles.flash_gas(m) {
                    update_cluster(&mut toxic_gas, &mut d_gas, pt, w.pos);
                } else if roles.flammable_powder(m) {
                    update_cluster(&mut brimstone, &mut d_brim, pt, w.pos);
                } else if roles.slime(m) {
                    update_cluster(&mut slime, &mut d_slime, pt, w.pos);
                }
                if roles.conductive(m) {
                    let d = dist(dx, dy);
                    if d < d_cond {
                        d_cond = d;
                        conductive_near = Some(pt);
                    }
                }
            }
            dx += 3;
        }
        dy += 3;
    }

    let (miasma_cloud, brine_cloud) = match gas {
        Some(snap) => {
            let sz = sim.size();
            (
                gas_cloud_near(
                    snap,
                    sz,
                    w.pos,
                    GAS_COMBO_RADIUS_PX,
                    &snap.miasma,
                    GAS_DENSE_MIASMA,
                ),
                gas_cloud_near(
                    snap,
                    sz,
                    w.pos,
                    GAS_COMBO_RADIUS_PX,
                    &snap.brine,
                    GAS_BRINE_CONDUCT,
                ),
            )
        }
        None => (None, None),
    };

    EnemyIntel {
        view: *w,
        footing,
        ledge_left,
        ledge_right,
        oiled,
        wet,
        slimed,
        on_conductive,
        gunpowder,
        oil,
        toxic_gas,
        brimstone,
        slime,
        conductive_near,
        miasma_cloud,
        brine_cloud,
    }
}

pub(crate) fn build_intel(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    foes: &[ArtificerView],
) -> TacticalIntel {
    let roles = MaterialRoles::from_tables(sim.tables());
    let book = me
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let book_caps = BookCapabilities::of_book(sim.tables(), &roles, book);
    let gas = sim.gas_snapshot();
    let enemies = foes
        .iter()
        .map(|w| analyze_enemy(sim, &roles, gas.as_ref(), w))
        .collect();
    TacticalIntel {
        roles,
        book_caps,
        enemies,
        gas,
    }
}

/// Counts volatile / damaging cells near `pos` (for measuring new hazards created by a turn).
pub(crate) fn volatile_cells_near(sim: &Sim, roles: &MaterialRoles, pos: Px) -> i32 {
    let (gw, _) = sim.size();
    let cells = sim.cells();
    let w_usize = usize::from(gw);
    let mut n = 0i32;
    let mut dy = -20;
    while dy <= 20 {
        let y = pos.y + dy;
        let mut dx = -24;
        while dx <= 24 {
            let x = pos.x + dx;
            if let Some(m) = mat_at(sim, x, y)
                && m != MatId::AIR
            {
                let idx = (y as usize) * w_usize + x as usize;
                let burning = cells[idx].flags.contains(CellFlags::BURNING);
                if burning
                    || roles.corrosive(m)
                    || roles.lava(m)
                    || roles.igniter(m)
                    || roles.explosive(m)
                    || roles.flash_gas(m)
                    || roles.flammable_liquid(m)
                    || roles.flammable_powder(m)
                {
                    n += 1;
                }
            }
            dx += 4;
        }
        dy += 4;
    }
    n
}

/// Returns the y-coordinate of the rising Lava Tide plane when Sudden Death Lava Tide is active
/// or about to start next round. `None` when Lava Tide is not threatening yet.
pub(crate) fn lava_tide_y(sim: &Sim, info: &MatchInfo, roles: &MaterialRoles) -> Option<i32> {
    let sd = info.config.sudden_death;
    if sd.calamity != Some(Calamity::LavaTide) {
        return None;
    }
    let t = sim.turn();
    if !t.sudden_death && t.round + 1 < sd.start_round {
        return None;
    }
    let (gw, gh) = sim.size();
    let gh_i = i32::from(gh);
    let gw_i = i32::from(gw);
    let mut top_lava = gh_i;
    for k in 0..8 {
        let x = (gw_i * (2 * k + 1)) / 16;
        // Scan upward from bottom for continuous/pooled lava tide.
        let mut col_top = gh_i;
        for y in (0..gh_i).rev() {
            if mat_at(sim, x, y).is_some_and(|m| roles.lava(m)) {
                col_top = y;
            } else if col_top < gh_i && col_top - y > 12 {
                break;
            }
        }
        top_lava = top_lava.min(col_top);
    }
    if top_lava < gh_i {
        Some(top_lava)
    } else {
        // Warning round before first rise: anticipate the first tide step (~24 px).
        Some(gh_i - 24)
    }
}

/// Checks if a sampled trajectory passes within `tol` px of `target`.
pub(crate) fn path_passes_near(path: &[Px], target: Px, tol: i32) -> bool {
    let step = if path.len() > 64 { 4 } else { 2 };
    path.iter()
        .step_by(step)
        .any(|p| dist(p.x - target.x, p.y - target.y) <= tol)
}

/// Checks if any cell in a small box around `at` is conductive (`Water` or `Metal`).
pub(crate) fn conductive_near_point(sim: &Sim, roles: &MaterialRoles, at: Px, radius: i32) -> bool {
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if mat_at(sim, at.x + dx, at.y + dy).is_some_and(|m| roles.conductive(m)) {
                return true;
            }
        }
    }
    false
}

/// Checks if a Lightning Arc ray touches a conductive cell (`Water` or `Metal`) within `115 px`
/// of `foe_pos`, mirroring `Sim::arc`'s path + endpoint conduction flood.
pub(crate) fn arc_touches_conductive_near_foe(
    sim: &Sim,
    roles: &MaterialRoles,
    path: &[Px],
    end: Px,
    foe_pos: Px,
) -> bool {
    if dist(end.x - foe_pos.x, end.y - foe_pos.y) <= 115
        && conductive_near_point(sim, roles, end, 3)
    {
        return true;
    }
    for p in path.iter().step_by(4) {
        if dist(p.x - foe_pos.x, p.y - foe_pos.y) <= 115
            && mat_at(sim, p.x, p.y).is_some_and(|m| roles.conductive(m))
        {
            return true;
        }
    }
    false
}

/// Checks whether `me` is in immediate environmental danger that warrants escaping before casting.
pub(crate) fn self_in_urgent_danger(
    sim: &Sim,
    info: &MatchInfo,
    roles: &MaterialRoles,
    me: &ArtificerView,
) -> bool {
    if matches!(world::danger(sim, me), Some(Danger::Hot { .. })) {
        return true;
    }
    if dense_gas_hazard_at(sim, me) {
        return true;
    }
    let footing = analyze_footing(sim, roles, me);
    if footing.burning_underfoot {
        return true;
    }
    if footing.undercut_value >= 85 && footing.thickness <= 6 {
        return true;
    }
    if let Some(ty) = lava_tide_y(sim, info, roles)
        && me.pos.y + 44 >= ty
    {
        return true;
    }
    false
}

/// Finds the closest active igniter (`Fire`, `Ember`, `Lava`, or `BURNING` cell) within `radius`
/// px of `center` (for fuse-bridging `CastStroke` Gunpowder/Oil paint trails).
pub(crate) fn nearest_igniter_near(
    sim: &Sim,
    roles: &MaterialRoles,
    center: Px,
    radius: i32,
) -> Option<Px> {
    let (gw, _) = sim.size();
    let cells = sim.cells();
    let w_usize = usize::from(gw);
    let mut best: Option<(i32, Px)> = None;
    let mut dy = -radius;
    while dy <= radius {
        let y = center.y + dy;
        let mut dx = -radius;
        while dx <= radius {
            let x = center.x + dx;
            if let Some(m) = mat_at(sim, x, y) {
                let idx = (y as usize) * w_usize + x as usize;
                let burning = cells[idx].flags.contains(CellFlags::BURNING);
                if burning || roles.igniter(m) || roles.lava(m) {
                    let d = dist(dx, dy);
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, Px { x, y }));
                    }
                }
            }
            dx += 4;
        }
        dy += 4;
    }
    best.map(|(_, p)| p)
}

/// Finds the closest menacing liquid hazard (`Lava`, `Acid`, or `Oil`) near `me`'s footing for
/// solid `CastStroke` damming/plugging. Returns `(point, is_hot, is_acid)`.
pub(crate) fn nearby_liquid_hazard(
    sim: &Sim,
    roles: &MaterialRoles,
    me: &ArtificerView,
) -> Option<(Px, bool, bool)> {
    let mut best: Option<(i32, Px, bool, bool)> = None;
    let mut dy = -8;
    while dy <= 24 {
        let y = me.pos.y + dy;
        let mut dx = -48;
        while dx <= 48 {
            let x = me.pos.x + dx;
            let d = dist(dx, dy);
            if d >= 10
                && let Some(m) = mat_at(sim, x, y)
            {
                let is_lava = roles.lava(m);
                let is_acid = roles.corrosive(m);
                let is_oil = roles.flammable_liquid(m);
                if (is_lava || is_acid || is_oil) && best.is_none_or(|(bd, _, _, _)| d < bd) {
                    best = Some((d, Px { x, y }, is_lava, is_acid));
                }
            }
            dx += 4;
        }
        dy += 4;
    }
    best.map(|(_, p, hot, acid)| (p, hot, acid))
}

/// Terrain & elemental tactical score bonus (in HP-equivalent units) for a candidate shot
/// landing at `at` with preview `pv`. Fast O(1) arithmetic using precomputed [`TacticalIntel`].
pub(crate) fn candidate_terrain_bonus(
    sim: &Sim,
    me: &ArtificerView,
    profile: &SpellProfile,
    intel: &TacticalIntel,
    at: Px,
    path: &[Px],
) -> i32 {
    let roles = &intel.roles;
    let reach =
        i32::from(profile.max_blast_radius).max(if profile.total_cells >= 100 || profile.is_mine {
            22
        } else {
            14
        });
    let drill_hit_r = (i32::from(profile.shot.width) / 2 + 8).max(10);

    let mut bonus = 0i32;

    for foe in &intel.enemies {
        let d_foe = dist(at.x - foe.view.pos.x, at.y - foe.view.pos.y);

        // 1. Undercut / Drop-Pit / Shatter Tactics: carving, shattering, cleaving, burning,
        //    melting, or corroding footing over a pit/hazard.
        if foe.footing.undercut_value > 0 {
            let foot_pt = Px {
                x: foe.view.pos.x,
                y: foe.view.pos.y + world::H / 2 + (foe.footing.thickness / 2).min(12),
            };
            let fault_cleaves_foot = profile.is_fault
                && (at.x - foe.view.pos.x).abs() <= i32::from(profile.shot.width) / 2 + 12
                && at.y <= foot_pt.y + 10
                && foot_pt.y - at.y <= i32::from(profile.shot.range);
            let reaches_foot = dist(at.x - foot_pt.x, at.y - foot_pt.y) <= reach + 10
                || (profile.shot.kind == DeliveryKind::Drill
                    && path_passes_near(path, foot_pt, drill_hit_r))
                || fault_cleaves_foot;
            if reaches_foot {
                let can_blast = profile.max_blast_radius > 0
                    && profile.max_blast_power.saturating_add(20) >= foe.footing.hardness;
                let can_shatter = profile.shatters_terrain
                    && foe.footing.shatterable
                    && profile.max_shatter_power >= foe.footing.hardness;
                let can_corrode = profile.corrosive && foe.footing.corrodible;
                let can_burn_melt =
                    profile.fire_igniter && (foe.footing.flammable || foe.footing.meltable);
                let can_drill_carve = profile.carves_soft
                    && (foe.footing.soft
                        || (profile.shot.kind == DeliveryKind::Drill
                            && profile.drill_power >= foe.footing.hardness));
                let can_burrow_carve = profile.has_burrow
                    && foe.footing.hardness < u8::MAX
                    && profile.burrow_power >= foe.footing.hardness;
                if can_blast
                    || can_shatter
                    || can_corrode
                    || can_burn_melt
                    || can_drill_carve
                    || can_burrow_carve
                {
                    let mut u = foe.footing.undercut_value * 65 / 100;
                    if (can_blast
                        && i32::from(profile.max_blast_radius) * 2 >= foe.footing.thickness)
                        || can_shatter
                        || (can_corrode && foe.footing.thickness <= 14)
                        || (can_burn_melt && foe.footing.thickness <= 12)
                    {
                        u += if fault_cleaves_foot { 24 } else { 18 };
                    }
                    // Prefer aiming `burrow_mole` shots into/through the footing itself rather
                    // than stopping early on the enemy's torso above the bridge.
                    if can_burrow_carve && at.y >= foe.view.pos.y + world::H / 2 {
                        u += 36;
                    }
                    bonus += u;
                }
            }
        }

        // 1b. Terrain-Flux Construct / Vortex / Burrow Synergy (`earth_pillar`,
        //     `worldforge_monolith`, `boulder_drop`, `singularity_collapse`, `burrow_mole`).
        if profile.is_pillar {
            let pillar_half_w = i32::from(profile.shot.width) / 2 + 10;
            if (at.x - foe.view.pos.x).abs() <= pillar_half_w
                && at.y >= foe.view.pos.y - 8
                && at.y <= foe.view.pos.y + 30
            {
                bonus += if profile.is_ultimate { 55 } else { 38 };
                if foe.ledge_left >= 40 || foe.ledge_right >= 40 {
                    bonus += 40;
                }
                if profile.places_gunpowder {
                    bonus += 32;
                }
            }
        }
        if profile.is_boulder && d_foe <= i32::from(profile.shot.range) + 18 {
            bonus += if profile.places_bouncy && (foe.ledge_left >= 40 || foe.ledge_right >= 40) {
                32
            } else {
                20
            };
        }
        if profile.vortex_radius > 0 && d_foe <= i32::from(profile.vortex_radius) {
            let vr = i32::from(profile.vortex_radius).max(1);
            bonus += 16 + 26 * (vr - d_foe) / vr;
        }
        if profile.has_burrow
            && d_foe <= reach + 18
            && world::line_of_sight(sim, me.pos, foe.view.pos).is_some()
        {
            bonus += 24;
        }

        // 2. Elemental Ignition & Chain-Reaction Combos.
        if foe.oiled && profile.fire_igniter && d_foe <= reach + 12 {
            bonus += 45;
        }
        if let Some((cnt, gp)) = foe.gunpowder
            && (profile.fire_igniter || profile.electric || profile.max_blast_radius > 0)
            && (dist(at.x - gp.x, at.y - gp.y) <= reach + 12
                || (profile.shot.kind == DeliveryKind::Drill
                    && path_passes_near(path, gp, drill_hit_r)))
        {
            bonus += 45 + (cnt * 2).min(35);
        }
        if let Some((cnt, gas)) = foe.toxic_gas
            && (profile.fire_igniter || profile.electric)
            && (dist(at.x - gas.x, at.y - gas.y) <= reach + 16
                || path_passes_near(path, gas, drill_hit_r.max(14)))
        {
            bonus += 45 + (cnt * 2).min(35);
        }
        if let Some((peak, mp)) = foe.miasma_cloud
            && (profile.fire_igniter || profile.max_blast_radius > 0)
            && (dist(at.x - mp.x, at.y - mp.y) <= reach + 20
                || path_passes_near(path, mp, drill_hit_r.max(16)))
        {
            bonus += 25 + i32::from(peak.saturating_sub(GAS_DENSE_MIASMA) / 180).min(20);
        }
        if profile.electric
            && let Some((peak, bp)) = foe.brine_cloud
            && (intel
                .gas
                .as_ref()
                .is_some_and(|g| arc_touches_brine_near_foe(g, sim.size(), path, at, foe.view.pos))
                || dist(at.x - bp.x, at.y - bp.y) <= reach + 24)
        {
            bonus += 30 + i32::from(peak.saturating_sub(GAS_BRINE_CONDUCT) / 200).min(18);
        }
        if let Some((cnt, oil)) = foe.oil
            && profile.fire_igniter
            && (dist(at.x - oil.x, at.y - oil.y) <= reach + 12
                || (profile.shot.kind == DeliveryKind::Drill
                    && path_passes_near(path, oil, drill_hit_r)))
        {
            bonus += 35 + cnt.min(30);
        }
        if let Some((cnt, brim)) = foe.brimstone
            && profile.fire_igniter
            && (dist(at.x - brim.x, at.y - brim.y) <= reach + 12
                || (profile.shot.kind == DeliveryKind::Drill
                    && path_passes_near(path, brim, drill_hit_r)))
        {
            bonus += 30 + cnt.min(25);
        }
        if (foe.slimed || foe.slime.is_some()) && (profile.places_flux || profile.electric) {
            let target = foe.slime.map_or(foe.view.pos, |(_, p)| p);
            if dist(at.x - target.x, at.y - target.y) <= reach + 14 {
                bonus += 45;
            }
        }

        // 3. Conductive Shock Combos (Wet enemy or Water/Metal conduction flood).
        if profile.electric {
            if foe.wet && d_foe <= reach + 18 {
                bonus += 45;
            }
            if foe.on_conductive || foe.wet {
                let conducts = if profile.shot.kind == DeliveryKind::Arc {
                    arc_touches_conductive_near_foe(sim, roles, path, at, foe.view.pos)
                } else {
                    d_foe <= 45 || (d_foe <= 115 && conductive_near_point(sim, roles, at, 4))
                };
                if conducts {
                    bonus += 55;
                }
            }
        }

        // 4. Knockback / Hazard-Dunk / Ring-Out positioning.
        if profile.high_knockback && d_foe <= reach + 14 {
            if foe.ledge_right >= 40 && at.x <= foe.view.pos.x + 4 {
                bonus += foe.ledge_right * 45 / 100;
            }
            if foe.ledge_left >= 40 && at.x >= foe.view.pos.x - 4 {
                bonus += foe.ledge_left * 45 / 100;
            }
        }

        // 5. Elemental Setup & Multi-Stage Combo Delivery Bonus (scaled smoothly by proximity so
        //    multi-stage Ultimates and flasks prefer dead-on impacts over 30-px wall duds!).
        let setup_r = reach + 14;
        if d_foe < setup_r {
            let prox = (setup_r - d_foe).max(1);
            let mut raw = 0i32;
            if profile.is_self_combo {
                raw += if profile.is_ultimate { 60 } else { 36 };
            }
            if profile.places_oil && !foe.oiled && intel.book_caps.has_fire_igniter {
                raw += 26;
            }
            if profile.places_water && !foe.wet && intel.book_caps.has_electric {
                raw += 28;
            }
            if profile.corrosive && foe.footing.corrodible {
                raw += 24;
            }
            if profile.places_lava {
                raw += 42;
            } else if profile.places_hazard && !profile.corrosive {
                raw += 28;
            }
            if profile.places_gunpowder || profile.places_gas || profile.places_brimstone {
                raw += 24;
            }
            if profile.is_mine {
                raw += 20;
            }
            if profile.cryo && (foe.wet || foe.on_conductive) {
                raw += 20;
            }
            if raw > 0 {
                // Scale smoothly from 40% at rim to 100% dead-center; extra +12 when clear LOS to
                // enemy so on_impact payloads (e.g. Tempest Apocalypse 5-way Arc) aren't walled off.
                let mut scaled = raw * (40 + 60 * prox / setup_r) / 100;
                if world::line_of_sight(sim, at, foe.view.pos).is_none() {
                    scaled += 12;
                }
                bonus += scaled;
            }
        }
    }

    // Discount tactical bonus if the impact is dangerously close to ourselves (especially bouncing
    // sawblades, which can rebound into their caster after bounce 1).
    let self_d = dist(at.x - me.pos.x, at.y - me.pos.y);
    let safe_r = if profile.shot.kind == DeliveryKind::Saw {
        44
    } else {
        (reach + 14).max(26)
    };
    if bonus > 0 && self_d < safe_r {
        bonus /= 2;
    }

    bonus
}

/// Shortest angular difference in tenths of a degree (`0..=1800`).
pub(crate) fn angle_diff(a: i32, b: i32) -> i32 {
    let d = (a - b).rem_euclid(3600);
    d.min(3600 - d)
}

/// Targeted bearings (tenths of a degree, `0..3600`) for one spell slot: direct enemy bearings,
/// bridge/footing undercut points, pillar launch spots, and nearby reactive/conductive targets.
pub(crate) fn targeted_bearings(
    me: &ArtificerView,
    intel: &TacticalIntel,
    profile: &SpellProfile,
) -> Vec<i32> {
    let mut targets: Vec<Px> = Vec::new();
    for foe in &intel.enemies {
        targets.push(foe.view.pos);
        if foe.footing.undercut_value > 0 || profile.is_fault {
            targets.push(Px {
                x: foe.view.pos.x,
                y: foe.view.pos.y + world::H / 2 + (foe.footing.thickness / 2).min(10),
            });
        }
        if profile.is_pillar {
            let fy = foe.view.pos.y + world::H / 2 + 2;
            targets.push(Px {
                x: foe.view.pos.x,
                y: fy,
            });
            if foe.ledge_right >= 40 {
                targets.push(Px {
                    x: foe.view.pos.x - 6,
                    y: fy,
                });
            }
            if foe.ledge_left >= 40 {
                targets.push(Px {
                    x: foe.view.pos.x + 6,
                    y: fy,
                });
            }
        }
        if profile.fire_igniter || profile.electric || profile.max_blast_radius > 0 {
            if let Some((_, gp)) = foe.gunpowder {
                targets.push(gp);
            }
            if let Some((_, gas)) = foe.toxic_gas {
                targets.push(gas);
            }
            if let Some((_, mp)) = foe.miasma_cloud {
                targets.push(mp);
            }
        }
        if profile.electric
            && let Some((_, bp)) = foe.brine_cloud
        {
            targets.push(bp);
        }
        if profile.fire_igniter {
            if let Some((_, oil)) = foe.oil {
                targets.push(oil);
            }
            if let Some((_, brim)) = foe.brimstone {
                targets.push(brim);
            }
        }
        if profile.electric
            && (foe.on_conductive || foe.wet)
            && let Some(cond) = foe.conductive_near
        {
            targets.push(cond);
        }
        if (profile.places_flux || profile.electric)
            && let Some((_, sl)) = foe.slime
        {
            targets.push(sl);
        }
    }

    let mut out: Vec<i32> = Vec::new();
    let push_uniq = |out: &mut Vec<i32>, a: i32| {
        let a = a.rem_euclid(3600);
        if out.iter().all(|&x| angle_diff(x, a) >= 20) {
            out.push(a);
        }
    };

    for pt in targets {
        let dx = pt.x - me.pos.x;
        let dy = pt.y - me.pos.y;
        if dx == 0 && dy == 0 {
            continue;
        }
        let b = crate::decideg_from_angle(crate::obs::bearing(dx, -dy));
        push_uniq(&mut out, b);
        // Slight gravity loft for low-gravity/flat ballistic shots or downward arcs.
        if !profile.is_instant && profile.shot.gravity_pct > 0 {
            let loft = if dx >= 0 { 45 } else { -45 };
            push_uniq(&mut out, b + loft);
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// Builds the angle list for one Tactical slot while strictly respecting the per-slot preview
/// budget (`base_grid.len()`).
///
/// - Instant slots (`Arc`, `Drill`, `Brush`) sweep full 360° (72 angles at 5° step) + targeted
///   bearings at a single power (`100%`), costing far fewer previews than a 6-power ballistic slot!
/// - Ballistic slots combine `base_grid` with up to 6 targeted bearings (including downward
///   bearings and bridge/fuel/pool targets), trimming least-relevant far-backwards grid angles so
///   the total angle count never exceeds `base_grid.len()`.
pub(crate) fn angles_for_slot(
    me: &ArtificerView,
    intel: &TacticalIntel,
    profile: &SpellProfile,
    base_grid: &[i32],
) -> Vec<i32> {
    let targeted = targeted_bearings(me, intel, profile);
    if profile.is_instant {
        let count = (72 * base_grid.len() / 46).clamp(12, 72) as i32;
        let mut out: Vec<i32> = (0..count).map(|k| k * 3600 / count).collect();
        for a in targeted {
            if out.iter().all(|&x| angle_diff(x, a) >= 15) {
                out.push(a);
            }
        }
        return out;
    }

    let extra: Vec<i32> = targeted
        .into_iter()
        .filter(|&a| base_grid.iter().all(|&g| angle_diff(g, a) >= 20))
        .take(6.min(base_grid.len() / 3))
        .collect();
    if extra.is_empty() {
        return base_grid.to_vec();
    }

    // Determine primary enemy side so we trim least-useful steep back-side angles first.
    let nearest_dx = intel
        .enemies
        .iter()
        .min_by_key(|f| {
            (
                dist(f.view.pos.x - me.pos.x, f.view.pos.y - me.pos.y),
                f.view.id,
            )
        })
        .map_or(1, |f| f.view.pos.x - me.pos.x);
    let back_side_right = nearest_dx < 0;

    let mut grid: Vec<i32> = base_grid.to_vec();
    let keep = base_grid.len().saturating_sub(extra.len());
    // Sort grid so back-side steep angles (and then odd-indexed upper angles) sit at the end.
    grid.sort_by_key(|&a| {
        let is_back = if back_side_right { a < 900 } else { a > 900 };
        let elev = if a <= 900 { a } else { 1800 - a };
        (is_back, elev, a)
    });
    grid.truncate(keep);
    grid.extend(extra);
    grid
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{GAS_H, GAS_W, Needs, TurnPhase};
    use std::sync::Arc;

    fn make_snap(w: u16, h: u16) -> GasSnapshot {
        let n = usize::from(w) * usize::from(h);
        GasSnapshot {
            w,
            h,
            tick: 1,
            vx: vec![0; n],
            vy: vec![0; n],
            mist: vec![],
            flavor: vec![0; n],
            neutral: vec![0; n],
            miasma: vec![0; n],
            brine: vec![0; n],
            ether: vec![0; n],
            steam: vec![0; n],
            flame: vec![0; n],
            gust: vec![0; n],
        }
    }

    fn setup_duel(book_a: &str, book_b: &str) -> (Sim, MatchInfo) {
        let set = content::load(&content::builtin::files()).expect("content");
        let tables = Arc::new(content::compile(&set).expect("compile"));
        let books: Vec<_> = content::starter::books(&tables)
            .expect("books")
            .into_iter()
            .map(|(b, _)| b)
            .collect();
        let levels = content::builtin::levels().expect("levels");
        let level = &levels
            .iter()
            .find(|(id, _)| *id == "drowned_apothecary")
            .expect("drowned_apothecary")
            .1;
        let find = |name: &str| {
            books
                .iter()
                .find(|b| b.name.eq_ignore_ascii_case(name))
                .expect("book")
                .clone()
        };
        let seats = [
            content::LocalSeat {
                team: sim::TeamId(0),
                spellbook: find(book_a),
                skin: None,
            },
            content::LocalSeat {
                team: sim::TeamId(1),
                spellbook: find(book_b),
                skin: None,
            },
        ];
        let (start, blobs) =
            content::local_start(1, sim::MatchConfig::duel(), level, &seats).expect("start");
        let init = content::resolve(&start, &blobs, &tables).expect("resolve");
        let mut sim = Sim::new(tables, &init).expect("sim");
        let info = MatchInfo::from_init(&init);
        let mut ev = Vec::new();
        while sim.turn().phase != TurnPhase::Action || !matches!(sim.needs(), Needs::Input(_)) {
            sim.tick(sim::TickInput::default(), &mut ev);
            ev.clear();
        }
        (sim, info)
    }

    #[test]
    fn gas_helpers_detect_hazards_and_score_miasma_and_brine_combos() {
        let (sim, info) = setup_duel("Ignis", "Volta");
        let arts = sim.artificers();
        let me = arts[0];
        let foe = arts[1];
        let sz = sim.size();
        let roles = MaterialRoles::from_tables(sim.tables());

        // Empty snapshot: zero hazard, no clouds.
        let empty = make_snap(GAS_W, GAS_H);
        assert_eq!(gas_at_artificer(&empty, sz, &me), GasSample::default());
        assert!(gas_cloud_near(&empty, sz, foe.pos, 40, &empty.miasma, GAS_DENSE_MIASMA).is_none());

        // Place dense Miasma near foe (offset by 8 px) and dense Brine at foe.
        let mut snap = make_snap(GAS_W, GAS_H);
        let mi = gas_idx(&snap, sz, foe.pos.x + 8, foe.pos.y).expect("miasma idx");
        snap.miasma[mi] = 3_400;
        let bi = gas_idx(&snap, sz, foe.pos.x, foe.pos.y).expect("brine idx");
        snap.brine[bi] = 3_600;
        let fi = gas_idx(&snap, sz, me.pos.x, me.pos.y).expect("flame idx");
        snap.flame[fi] = GAS_DENSE_FLAME;

        let gs_me = gas_at_artificer(&snap, sz, &me);
        assert_eq!(gs_me.flame, GAS_DENSE_FLAME);
        let gs_foe = gas_at_artificer(&snap, sz, &foe);
        assert_eq!(gs_foe.brine, 3_600);
        assert!(arc_touches_brine_near_foe(
            &snap,
            sz,
            &[me.pos, foe.pos],
            foe.pos,
            foe.pos
        ));

        let book_ignis = info.book(sim::SeatId(0)).expect("ignis");
        let book_volta = info.book(sim::SeatId(1)).expect("volta");
        let spark_prof = SpellProfile::of_spell(sim.tables(), &roles, 0, &book_ignis.spells[0].0)
            .expect("Ignis fire spell");
        // Find an electrical Volta spell, including a triggered payload.
        let arc_prof = (0..sim::SLOTS as u8)
            .find_map(|slot| {
                let (sp, _) = book_volta.slot(slot)?;
                let p = SpellProfile::of_spell(sim.tables(), &roles, slot, &sp.0)?;
                p.electric.then_some(p)
            })
            .expect("Volta electrical spell");

        let base_intel = TacticalIntel {
            roles,
            book_caps: BookCapabilities::of_book(sim.tables(), &roles, book_ignis),
            enemies: vec![analyze_enemy(&sim, &roles, None, &foe)],
            gas: None,
        };
        let gas_intel = TacticalIntel {
            roles,
            book_caps: BookCapabilities::of_book(sim.tables(), &roles, book_ignis),
            enemies: vec![analyze_enemy(&sim, &roles, Some(&snap), &foe)],
            gas: Some(snap),
        };
        assert!(gas_intel.enemies[0].miasma_cloud.is_some());
        assert!(gas_intel.enemies[0].brine_cloud.is_some());

        // Miasma boosts spark/explosive score near foe.
        let s_no_gas =
            candidate_terrain_bonus(&sim, &me, &spark_prof, &base_intel, foe.pos, &[foe.pos]);
        let s_with_gas =
            candidate_terrain_bonus(&sim, &me, &spark_prof, &gas_intel, foe.pos, &[foe.pos]);
        assert!(
            s_with_gas > s_no_gas,
            "expected Miasma ignition bonus: {s_with_gas} vs {s_no_gas}"
        );

        // Brine boosts lightning_arc score when ray passes through conductive Brine near foe.
        let a_no_gas = candidate_terrain_bonus(
            &sim,
            &me,
            &arc_prof,
            &base_intel,
            foe.pos,
            &[me.pos, foe.pos],
        );
        let a_with_gas = candidate_terrain_bonus(
            &sim,
            &me,
            &arc_prof,
            &gas_intel,
            foe.pos,
            &[me.pos, foe.pos],
        );
        assert!(
            a_with_gas > a_no_gas,
            "expected Brine arc conductance bonus: {a_with_gas} vs {a_no_gas}"
        );
    }
}
