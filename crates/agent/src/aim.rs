//! Aim preview (tech §5.3, CD §5.2). The sim owns the trajectory (`Sim::preview_shot`, Fable's
//! ruling; A3 shares it with the tick pipeline). This module decides how much of it a caller sees
//! and summarises spells for the observation and the bots.
//!
//! - The HUD arc and an LLM's `preview` see [`HUD_TICKS`] (0.6 s), a human's view.
//! - Bots (and E2's `solve`) may look further, up to the sim's clamp of 600 ticks.

use sim::tables::{Behaviour, DeliveryKind, ModuleKind, StatMod};
use sim::{
    Angle, ArtificerId, Fx, MatId, ModuleRef, PreviewHit, Px, RejectReason, ShotPreview, Sim,
    Tables,
};

/// Whether this spell earns Ultimate power, independent of its storage position.
pub fn is_ultimate(t: &Tables, book: &sim::Spellbook, slot: u8) -> bool {
    book.slot(slot)
        .is_some_and(|(spell, _)| sim::is_ultimate(sim::spell_weight(t, &spell.0)))
}

/// The HUD arc: 0.6 s at 60 Hz (CD §5.2).
pub const HUD_TICKS: u16 = 36;

/// The human-visible arc of a cast: `Sim::preview_shot` with [`HUD_TICKS`].
pub fn hud_arc(
    sim: &Sim,
    artificer: ArtificerId,
    slot: u8,
    aim: Angle,
    power: u8,
    out: &mut ShotPreview,
) -> Result<(), RejectReason> {
    sim.preview_shot(artificer, slot, aim, power, HUD_TICKS, out)
}

/// Where a previewed shot takes effect: its impact, unless it left the map.
pub fn landing(p: &ShotPreview) -> Option<Px> {
    p.impact
        .filter(|i| i.hit != PreviewHit::OutOfBounds)
        .map(|i| i.at)
}

/// Base stats of a spell's first delivery after the stat modifiers before it, for the
/// observation's spell summary and the bots' first-pass damage estimate. Not a trajectory: ask
/// `Sim::preview_shot` for that, or replay on a cloned sim for the full outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShotParams {
    /// Delivery module index.
    pub module: u8,
    pub kind: DeliveryKind,
    /// Full-power launch speed from the module table, Fx/tick (0 when the module has none).
    pub speed: Fx,
    pub gravity_pct: u16,
    pub wind_pct: u16,
    pub damage: u16,
    /// The largest blast the spell can set off: the delivery's own or a later module's (a
    /// trigger payload). Index into `Tables::blasts`.
    pub blast: Option<u8>,
    /// Real crater radius of the spell's largest blast, after `CraterPct` modifiers and the sim's
    /// crater cap (computed by `sim::spell_blast_radius`, the same source the sim uses).
    pub blast_radius: Option<u16>,
    pub copies: u8,
    /// Reach, length or radius of the first delivery (`range + phase_step` for Paint).
    pub range: u16,
    /// Width, thickness or brush radius of the first delivery (after `CraterPct` for Paint/Drill).
    pub width: u16,
    /// Ink or cell count after `CellsPct` (capped at `STROKE_MAX_INK` for Paint).
    pub cells: u16,
    /// Bound material on the first delivery, if any.
    pub material: Option<MatId>,
    /// Whether the spell has a trigger + payload stage after the first delivery.
    pub has_trigger: bool,
}

impl ShotParams {
    /// `None` when the spell has no delivery module (the sim rejects such a cast as `BadSpell`).
    pub fn of_spell(t: &Tables, spell: &[ModuleRef]) -> Option<ShotParams> {
        let (mut dmg_pct, mut grav_pct, mut crater_pct, mut cells_pct, mut copies, mut phase_step) =
            (100u32, 100u32, 100u32, 100u32, 1u8, 0u16);
        let blast = spell
            .iter()
            .filter_map(|r| t.modules.get(usize::from(r.module)))
            .filter_map(|m| m.stats.blast)
            .max_by_key(|&b| (t.blasts.get(usize::from(b)).map_or(0, |b| b.damage), b));
        let blast_radius = sim::spell_blast_radius(t, spell);
        let targets = sim::rune_targets(t, spell);
        let root = spell.iter().position(|r| {
            t.modules
                .get(usize::from(r.module))
                .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
        })?;
        let has_trigger = spell.iter().zip(targets).any(|(r, target)| {
            target == Some(root as u8)
                && t.modules
                    .get(usize::from(r.module))
                    .is_some_and(|m| matches!(m.kind, ModuleKind::Trigger(_)))
        });
        for (mref, target) in spell.iter().zip(targets) {
            if target != Some(root as u8) {
                continue;
            }
            let m = t.modules.get(usize::from(mref.module))?;
            for md in &m.mods {
                match *md {
                    StatMod::Copies(n) => copies = n.clamp(1, 5),
                    StatMod::DamagePct(p) => dmg_pct = dmg_pct.saturating_mul(u32::from(p)) / 100,
                    StatMod::GravityPct(p) => {
                        grav_pct = grav_pct.saturating_mul(u32::from(p)) / 100
                    }
                    StatMod::CraterPct(p) => {
                        crater_pct = crater_pct.saturating_mul(u32::from(p)) / 100
                    }
                    StatMod::CellsPct(p) => {
                        cells_pct = cells_pct.saturating_mul(u32::from(p)) / 100
                    }
                    _ => {}
                }
            }
            for b in &m.behaviours {
                if let Behaviour::PhaseStep { distance } = *b {
                    phase_step = phase_step.saturating_add(distance).min(128);
                }
            }
            if let ModuleKind::Delivery(kind) = m.kind {
                let s = m.stats;
                let pct =
                    |v: u32, p: u32| u16::try_from(v.saturating_mul(p) / 100).unwrap_or(u16::MAX);
                let range = if kind == DeliveryKind::Paint {
                    s.range.saturating_add(phase_step)
                } else {
                    s.range
                };
                let cells = if kind == DeliveryKind::Paint {
                    pct(u32::from(s.cells), cells_pct).min(sim::STROKE_MAX_INK)
                } else {
                    pct(u32::from(s.cells), cells_pct)
                };
                let width = match kind {
                    DeliveryKind::Paint => {
                        pct(u32::from(s.width.max(1)), crater_pct).clamp(1, sim::STROKE_MAX_RADIUS)
                    }
                    DeliveryKind::Drill => {
                        let base = if s.width > 0 { s.width } else { 14 };
                        pct(u32::from(base), crater_pct).clamp(1, 36)
                    }
                    _ => s.width,
                };
                return Some(ShotParams {
                    module: mref.module,
                    kind,
                    speed: s.speed,
                    gravity_pct: pct(u32::from(s.gravity_pct), grav_pct),
                    wind_pct: s.wind_pct,
                    damage: pct(u32::from(s.damage), dmg_pct),
                    blast,
                    blast_radius,
                    copies,
                    range,
                    width,
                    cells,
                    material: mref.material,
                    has_trigger,
                });
            }
        }
        None
    }
}
