//! `validate_spellbook` (tech §3.4, `artificer-spec.md` §1–§2): one pure function used by the
//! Spellcraft UI, the harness, `content::resolve` and [`crate::Sim::new`]. Every rejection maps
//! to a visible UI error.
//!
//! It lives in `sim` (re-exported by `content`) so that `Sim::new` can refuse an invalid book
//! with `InitError::BadSpellbook` without depending on `content`.

mod workshop;
use crate::tables::ModuleKind;
use crate::{ModuleRef, SLOTS, Spellbook, Tables};
pub use workshop::{MAX_RAYS, match_book, rune_activity, split_info, workshop_book, workshop_rune};

/// Transport ceiling, including hidden 8-byte stencils. A 100 point book
/// can hold at most 16 stencils (144 entries) and four 1-point runes.
pub const SPELL_MAX_MODULES: usize = 192;
/// Legacy generator hints. Slots have no individual price limit.
pub const SPELL_MAX_PTS: u16 = 10;
pub const ULTIMATE_MAX_PTS: u16 = 20;
pub const BOOK_MAX_PTS: u16 = 100;
/// Includes any dormant draft runes and eight rows per shape.
pub const BOOK_WIRE_MAX_MODULES: usize = BOOK_MAX_PTS as usize + 3 * (BOOK_MAX_PTS as usize / 6);
pub const MAX_COOLDOWN: u8 = crate::cooldown_turns(crate::COOLDOWN_CAP_TICKS);
/// Each link needs a trigger, a delivery and five points of extra delivery cost.
pub const MAX_TRIGGERS: u8 = (BOOK_MAX_PTS / 7) as u8;

pub const STAMP_PRESETS: [(&str, u64); 4] = [
    ("Disc", 0x3c7e_ffff_ffff_7e3c),
    ("Wall", 0x1818_1818_1818_1818),
    ("Platform", 0x0000_00ff_ff00_0000),
    ("Dome", 0x8181_8181_8142_423c),
];

fn id(t: &Tables, r: ModuleRef) -> &str {
    t.modules.get(usize::from(r.module)).map_or("", |m| &m.id)
}

/// Eight little-endian rows after Create Terrain use the existing one-byte
/// parameter as a bit mask. These bytes are never looked up in the material table.
pub fn terrain_stamp(t: &Tables, rail: &[ModuleRef], index: usize) -> u64 {
    let default = STAMP_PRESETS[0].1;
    let Some(rows) = rail.get(index.saturating_add(1)..index.saturating_add(9)) else {
        return default;
    };
    let mut bits = [0; 8];
    for (byte, r) in bits.iter_mut().zip(rows) {
        if id(t, *r) != "stamp_row" {
            return default;
        }
        *byte = r.material.map_or(0, |m| m.0);
    }
    u64::from_le_bytes(bits)
}

pub fn set_terrain_stamp(t: &Tables, rail: &mut Vec<ModuleRef>, index: usize, mask: u64) {
    if !rail
        .get(index)
        .is_some_and(|r| id(t, *r) == "create_terrain")
    {
        return;
    }
    let Some(module) = t
        .modules
        .iter()
        .position(|m| m.id == "stamp_row")
        .and_then(|i| u8::try_from(i).ok())
    else {
        return;
    };
    let start = index + 1;
    let count = rail[start..]
        .iter()
        .take_while(|r| r.module == module)
        .count();
    if rail.len() - count + 8 > SPELL_MAX_MODULES {
        return;
    }
    rail.splice(
        start..start + count,
        mask.to_le_bytes().map(|b| ModuleRef {
            module,
            material: Some(crate::MatId(b)),
        }),
    );
}

pub fn uses_emitters(t: &Tables, rail: &[ModuleRef]) -> bool {
    rail.iter()
        .any(|r| matches!(id(t, *r), "ball" | "line" | "gas" | "brush" | "liquid"))
}

/// The subtotal includes every active effect and every extra-emission
/// charge. Cooldown purchases only add to the book's total price.
struct Price {
    subtotal: u16,
    total: u16,
    levels: u8,
    /// The shortest wait Cooldown levels can buy, in ticks.
    floor: u16,
}

/// The content marks what spells have to wait for: today only Lava. Asking for the mark and not
/// for the damage keeps every wait as it is when damage is tuned.
fn long_wait(t: &Tables, m: crate::MatId) -> bool {
    t.mat(m)
        .is_some_and(|m| m.tags.contains(crate::tables::MatTags::LONG_WAIT))
}

/// Whether this rune places lava while it is active. It asks about the
/// material, so every way of placing it follows one rule.
pub fn places_lava(t: &Tables, r: ModuleRef) -> bool {
    r.material.is_some_and(|m| long_wait(t, m)) || id(t, r) == "volcano"
}

fn lava_floor(t: &Tables, rail: &[ModuleRef], active: &[bool]) -> u16 {
    let lava = uses_emitters(t, rail)
        && rail
            .iter()
            .zip(active)
            .any(|(r, on)| *on && places_lava(t, *r));
    if lava {
        crate::LAVA_FLOOR_TICKS
    } else {
        crate::COOLDOWN_FLOOR_TICKS
    }
}

fn price(t: &Tables, rail: &[ModuleRef]) -> Price {
    let targets = rune_targets(t, rail);
    let mut active = workshop::candidates(t, rail, &targets);
    price_purchases(t, rail, &targets, &mut active)
}

/// Price the active emission tree before counting Cooldown levels. Only
/// levels that still reduce its exact wait are active and charge points.
fn price_purchases(
    t: &Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>; SPELL_MAX_MODULES],
    active: &mut [bool; SPELL_MAX_MODULES],
) -> Price {
    let mut cost = 0u16;
    let mut deliveries = 0;
    let mut rays = 1u16;
    let mut fan = [1u16; SPELL_MAX_MODULES];
    for (i, r) in rail.iter().take(SPELL_MAX_MODULES).enumerate() {
        let Some(m) = t.modules.get(usize::from(r.module)) else {
            continue;
        };
        if !active[i] || m.id == "cooldown_up" {
            continue;
        }
        cost = cost.saturating_add(u16::from(m.pts));
        match m.kind {
            ModuleKind::Delivery(_) => {
                if deliveries > 0 {
                    cost = cost.saturating_add(5).saturating_add(rays - 1);
                }
                deliveries += 1;
            }
            ModuleKind::Trigger(_) => {
                let owner = targets[i].map_or(i, usize::from);
                rays = rays.saturating_mul(fan[owner]);
                if m.id == "pulse" {
                    let levels = rail
                        .iter()
                        .enumerate()
                        .take(SPELL_MAX_MODULES)
                        .filter(|(j, r)| {
                            active[*j] && targets[*j] == targets[i] && id(t, **r) == "range_up"
                        })
                        .count() as u16;
                    rays = rays.saturating_mul(u16::from(crate::enhancement::pulse_count(levels)));
                }
            }
            ModuleKind::Modifier => {
                let Some(owner) = targets.get(i).copied().flatten().map(usize::from) else {
                    continue;
                };
                if workshop::is_split(&m.id) {
                    fan[owner] = (fan[owner] + 1).min(u16::from(workshop::MAX_RAYS));
                    continue;
                }
                for stat in &m.mods {
                    if let crate::tables::StatMod::Copies(n) = stat {
                        fan[owner] = fan[owner].max(u16::from((*n).clamp(1, 5)));
                    }
                }
            }
        }
    }
    let mut price = Price {
        subtotal: cost,
        total: cost,
        levels: 0,
        floor: lava_floor(t, rail, active),
    };
    let useful = crate::cooldown::useful_above(cost, price.floor);
    for (r, on) in rail.iter().zip(active) {
        if *on
            && let Some(m) = t.modules.get(usize::from(r.module))
            && m.id == "cooldown_up"
        {
            *on = price.levels < useful;
            if *on {
                price.levels += 1;
                price.total = price.total.saturating_add(u16::from(m.pts));
            }
        }
    }
    price
}

pub fn spell_points(t: &Tables, rail: &[ModuleRef]) -> u16 {
    price(t, rail).total
}

/// Total points and the part spent on active Cooldown levels. This lets
/// the shop explain why a change to another rune also buys or refunds
/// Cooldown, using one pass over the same purchases as the simulation.
pub fn spell_points_and_cooldown_fee(t: &Tables, rail: &[ModuleRef]) -> (u16, u16) {
    let p = price(t, rail);
    (p.total, p.total.saturating_sub(p.subtotal))
}

pub(crate) fn cooldown_inputs(t: &Tables, rail: &[ModuleRef]) -> (u16, u8, u16) {
    let price = price(t, rail);
    (price.subtotal, price.levels, price.floor)
}

/// Use this for a built spell. Rounding happens after the reduction in seconds.
pub fn spell_cooldown_turns(t: &Tables, rail: &[ModuleRef]) -> u8 {
    crate::cooldown_turns(crate::spell_cooldown_ticks(t, rail))
}

pub fn book_points(t: &Tables, book: &Spellbook) -> u16 {
    book.spells
        .iter()
        .chain(&book.ultimates)
        .fold(0u16, |sum, s| sum.saturating_add(spell_points(t, &s.0)))
}

/// Active points before Cooldown purchases. Use [`spell_cooldown_turns`]
/// or [`crate::spell_cooldown_ticks`] for a built spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellCost {
    pub pts: u16,
    pub triggers: u8,
}

/// Separate the active ingredients from purchases that only shorten the wait.
fn active_weight(tables: &Tables, rail: &[ModuleRef]) -> (u16, u8) {
    let mut weight = 0u16;
    let mut apex = false;
    let mut recovery = 0u8;
    let modern = uses_emitters(tables, rail);
    for (r, active) in rail.iter().zip(rune_activity(tables, rail)) {
        if active && let Some(m) = tables.modules.get(usize::from(r.module)) {
            if m.id == "cooldown_up" {
                recovery = recovery.saturating_add(1);
                continue;
            }
            weight = weight.saturating_add(u16::from(m.pts));
            apex |= m.ultimate_only;
        }
    }
    if apex && !modern {
        weight = weight.max(9);
    }
    (weight, recovery)
}

/// Cooldown reductions must leave the direct damage ceiling unchanged.
pub(crate) fn high_damage_cap(tables: &Tables, rail: &[ModuleRef]) -> bool {
    !uses_emitters(tables, rail) && is_ultimate(active_weight(tables, rail).0)
}

/// Old fixtures may still carry an Ultimate marker. No purchase in a
/// workshop recipe grants a tier, an opening lock or special respawn rules.
pub fn legacy_ultimate(tables: &Tables, rail: &[ModuleRef]) -> bool {
    !uses_emitters(tables, rail) && is_ultimate(spell_weight(tables, rail))
}

/// Workshop price before Cooldown levels. Archived books retain their
/// old weight for historical classifications only, never for recovery.
pub fn spell_weight(tables: &Tables, rail: &[ModuleRef]) -> u16 {
    if uses_emitters(tables, rail) {
        cooldown_inputs(tables, rail).0
    } else {
        active_weight(tables, rail).0
    }
}

pub const fn is_ultimate(weight: u16) -> bool {
    weight >= 9
}

/// Turn wait at a given price **before** any Cooldown purchases.
pub const fn spell_cooldown(weight: u16) -> u8 {
    crate::cooldown_turns(crate::cooldown_ticks_for(weight, 0))
}

/// All-heavy books still get a first turn. Ties use left-to-right order.
pub(crate) fn opener(costs: &[SpellCost; SLOTS]) -> usize {
    costs
        .iter()
        .enumerate()
        .min_by_key(|(_, cost)| cost.pts)
        .map_or(0, |(i, _)| i)
}

/// Why a spellbook is invalid. `slot` is the flat spell index `0..=6` (`0..=4` standard,
/// `5..=6` Ultimate); `pos` is a module's position `0..=4` inside that spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellbookError {
    /// Empty book or a malformed, oversized spell.
    ModuleCount {
        slot: u8,
        count: u8,
    },
    UnknownModule {
        slot: u8,
        pos: u8,
    },
    /// A material on a module that takes none, a missing one, or one not in its allowed list.
    BadMaterial {
        slot: u8,
        pos: u8,
    },
    /// Standard spell over [`SPELL_MAX_PTS`] or Ultimate over [`ULTIMATE_MAX_PTS`].
    SpellOverBudget {
        slot: u8,
        pts: u16,
    },
    /// Combined price over [`BOOK_MAX_PTS`].
    BookOverBudget {
        pts: u16,
    },
    /// No delivery anywhere in the spell.
    MissingDelivery {
        slot: u8,
    },
    /// Legacy error retained for readers of pre-18 validation results.
    Grammar {
        slot: u8,
        pos: u8,
    },
    /// An `ultimate_only` module placed in a standard slot (`0..=4`).
    UltimateOnlyInStandardSlot {
        slot: u8,
        pos: u8,
    },
    UnknownUtility,
    /// No standard spell in the book has a 0-turn cooldown (`spell_cooldown(pts, false) == 0`).
    NoZeroCdSpell,
}

/// Target delivery index for each rune. The compiler and editor share this read order.
/// Legacy modifiers look right. Composable emitters own following modifiers. The first trigger between two shots links the shot on its
/// left to the next group. Unpaired runes are dormant and carry no weight.
pub fn rune_targets(tables: &Tables, rail: &[ModuleRef]) -> [Option<u8>; SPELL_MAX_MODULES] {
    let mut targets = [None; SPELL_MAX_MODULES];
    let mut previous = None;
    let mut pending_trigger = None;
    let mut modifiers = Vec::new();
    let modern = uses_emitters(tables, rail);
    for (i, rune) in rail.iter().take(SPELL_MAX_MODULES).enumerate() {
        let Some(m) = tables.modules.get(usize::from(rune.module)) else {
            continue;
        };
        match m.kind {
            ModuleKind::Modifier => {
                if modern && previous.is_some() && pending_trigger.is_none() {
                    targets[i] = previous;
                } else {
                    modifiers.push(i);
                }
            }
            ModuleKind::Trigger(_) if previous.is_some() && pending_trigger.is_none() => {
                pending_trigger = Some(i)
            }
            ModuleKind::Trigger(_) => {}
            ModuleKind::Delivery(_) => {
                if let Some(trigger) = pending_trigger.take() {
                    targets[trigger] = previous;
                }
                for j in modifiers.drain(..) {
                    targets[j] = Some(i as u8);
                }
                previous = Some(i as u8);
                targets[i] = previous;
            }
        }
    }
    // A fan is a single shape. An earlier fan on the same emitter cannot
    // keep reducing damage, volume or the price of downstream payloads.
    // Resolve before attaching a terminal fork, which spends rebounds.
    if modern {
        let mut active = [None; SPELL_MAX_MODULES];
        for (i, r) in rail.iter().take(SPELL_MAX_MODULES).enumerate() {
            if let Some(owner) = targets[i]
                && !workshop::is_split(id(tables, *r))
                && tables.modules[usize::from(r.module)]
                    .mods
                    .iter()
                    .any(|s| matches!(s, crate::tables::StatMod::Copies(_)))
                && let Some(old) = active[usize::from(owner)].replace(i)
            {
                targets[old] = None;
            }
        }
    }
    // A fork after On Bounce without a new emitter splits the current
    // projectile. Its children retain the remaining bounce count.
    if modern
        && let (Some(trigger), Some(&fork)) = (pending_trigger, modifiers.first())
        && id(tables, rail[trigger]) == "on_bounce"
        && tables.modules[usize::from(rail[fork].module)]
            .mods
            .iter()
            .any(|s| matches!(s, crate::tables::StatMod::Copies(_)))
    {
        targets[trigger] = previous;
        if workshop::is_split(id(tables, rail[fork])) {
            for j in modifiers {
                if workshop::is_split(id(tables, rail[j])) {
                    targets[j] = previous;
                }
            }
        } else {
            targets[fork] = previous;
        }
    }
    targets
}

/// Check each independent rail and the Swift selection. The legacy array
/// boundary carries no rules. The book shares one purchase budget.
pub fn validate_spellbook(
    tables: &Tables,
    book: &Spellbook,
) -> Result<[SpellCost; SLOTS], Vec<SpellbookError>> {
    let mut errors = Vec::new();
    let mut costs = [SpellCost {
        pts: 0,
        triggers: 0,
    }; SLOTS];

    let fallback = tables.modules.iter().any(|m| m.id == "ball")
        && book
            .spells
            .iter()
            .chain(&book.ultimates)
            .any(|s| !s.0.is_empty());
    for (slot_idx, cost) in costs.iter_mut().enumerate() {
        let slot = slot_idx as u8; // 0..=6
        let Some((spell, _)) = book.slot(slot) else {
            continue;
        };
        let mods = &spell.0;
        if fallback && mods.is_empty() {
            continue;
        }
        if mods.is_empty() || mods.len() > SPELL_MAX_MODULES {
            errors.push(SpellbookError::ModuleCount {
                slot,
                count: mods.len().min(255) as u8,
            });
            continue;
        }
        let active = rune_activity(tables, mods);
        let mut has_delivery = false;
        let mut rows = 0;
        for (p, mref) in mods.iter().enumerate() {
            let pos = p as u8;
            let Some(m) = tables.modules.get(usize::from(mref.module)) else {
                errors.push(SpellbookError::UnknownModule { slot, pos });
                continue;
            };
            if m.id == "stamp_row" {
                if rows == 0 || mref.material.is_none() {
                    errors.push(SpellbookError::BadMaterial { slot, pos });
                } else {
                    rows -= 1;
                }
                continue;
            }
            if rows != 0 {
                errors.push(SpellbookError::BadMaterial { slot, pos });
            }
            if m.id == "create_terrain"
                && mods
                    .get(p + 1)
                    .is_some_and(|r| id(tables, *r) == "stamp_row")
            {
                rows = 8;
            }
            let material_ok = match mref.material {
                None => m.materials.is_empty(),
                Some(mat) => m.materials.contains(&mat),
            };
            if !material_ok {
                errors.push(SpellbookError::BadMaterial { slot, pos });
            }
            has_delivery |= matches!(m.kind, ModuleKind::Delivery(_));
            if matches!(m.kind, ModuleKind::Trigger(_)) && active[p] {
                cost.triggers += 1;
            }
        }
        if rows != 0 {
            errors.push(SpellbookError::BadMaterial {
                slot,
                pos: mods.len() as u8 - 1,
            });
        }
        if !has_delivery {
            errors.push(SpellbookError::MissingDelivery { slot });
        }
        cost.pts = spell_weight(tables, mods);
    }

    let count = book
        .spells
        .iter()
        .chain(&book.ultimates)
        .map(|s| s.0.len())
        .sum::<usize>();
    if errors.is_empty() && count > BOOK_WIRE_MAX_MODULES {
        errors.push(SpellbookError::ModuleCount {
            slot: 0,
            count: count.min(255) as u8,
        });
    }
    let pts = book_points(tables, book);
    if pts > BOOK_MAX_PTS {
        errors.push(SpellbookError::BookOverBudget { pts });
    }
    if tables.utilities.get(usize::from(book.swift.0)).is_none() {
        errors.push(SpellbookError::UnknownUtility);
    }

    if errors.is_empty() {
        Ok(costs)
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::{
        DeliveryKind, ModuleProps, ModuleStats, TriggerKind, UtilityKind, UtilityProps,
    };
    use crate::{MatId, ModuleRef, STANDARD_SLOTS, SpellRef, ULTIMATE_SLOTS, UtilityId};

    const MODIFIER: u8 = 0; // 1 pt
    const DELIVERY: u8 = 1; // 1 pt
    const TRIGGER: u8 = 2; // 1 pt
    const BIG: u8 = 3; // modifier, 6 pts
    const FLASK: u8 = 4; // delivery taking Water (15)
    const ULT_MOD: u8 = 5; // ultimate_only modifier, 4 pts

    #[test]
    fn cooldown_follows_active_weight() {
        assert_eq!(
            [0, 4, 5, 6, 7, 8, 9, 10, 11, 15, 16, 255].map(spell_cooldown),
            [0, 0, 1, 1, 2, 2, 3, 3, 4, 6, 6, 12]
        );
        let t = tables();
        assert_eq!(spell_weight(&t, &spell(&[DELIVERY, ULT_MOD]).0), 1);
        assert_eq!(spell_weight(&t, &spell(&[ULT_MOD, DELIVERY]).0), 9);
        assert_eq!(spell_weight(&t, &spell(&[TRIGGER, DELIVERY, TRIGGER]).0), 1);
    }

    fn module(
        kind: ModuleKind,
        pts: u8,
        materials: Vec<MatId>,
        ultimate_only: bool,
    ) -> ModuleProps {
        ModuleProps {
            id: String::new(),
            kind,
            pts,
            stats: ModuleStats::default(),
            mods: vec![],
            behaviours: vec![],
            materials,
            ultimate_only,
        }
    }

    fn tables() -> Tables {
        let mut t = Tables::minimal();
        t.modules = vec![
            module(ModuleKind::Modifier, 1, vec![], false),
            module(ModuleKind::Delivery(DeliveryKind::Bolt), 1, vec![], false),
            module(ModuleKind::Trigger(TriggerKind::OnImpact), 1, vec![], false),
            module(ModuleKind::Modifier, 6, vec![], false),
            module(
                ModuleKind::Delivery(DeliveryKind::Flask),
                1,
                vec![MatId(15)],
                false,
            ),
            module(ModuleKind::Modifier, 4, vec![], true),
        ];
        t.utilities = vec![UtilityProps {
            id: "gust_wave".into(),
            kind: UtilityKind::Gust,
            cooldown_turns: 1,
            range: 70,
            material: None,
        }];
        t
    }

    fn spell(ids: &[u8]) -> SpellRef {
        SpellRef(
            ids.iter()
                .map(|&m| ModuleRef {
                    module: m,
                    material: None,
                })
                .collect(),
        )
    }

    fn book(
        spells: [SpellRef; STANDARD_SLOTS],
        ultimates: [SpellRef; ULTIMATE_SLOTS],
    ) -> Spellbook {
        Spellbook {
            name: "t".into(),
            spell_names: Default::default(),
            spells,
            ultimates,
            swift: UtilityId(0),
        }
    }

    fn bolt() -> SpellRef {
        spell(&[DELIVERY])
    }

    #[test]
    fn accepts_the_full_grammar_and_ultimates() {
        let b = book(
            [
                spell(&[MODIFIER, DELIVERY, TRIGGER, MODIFIER, DELIVERY]),
                spell(&[DELIVERY, TRIGGER, DELIVERY, TRIGGER, DELIVERY]),
                bolt(),
                bolt(),
                bolt(),
            ],
            [spell(&[ULT_MOD, BIG, BIG, DELIVERY]), bolt()],
        );
        let costs = validate_spellbook(&tables(), &b).unwrap();
        assert_eq!(costs[0].pts, 5);
        assert_eq!(costs[1].triggers, 2);
        assert_eq!(costs[5].pts, 17);
        assert_eq!(b.slot(0).map(|(_, u)| u), Some(false));
        assert_eq!(b.slot(4).map(|(_, u)| u), Some(false));
        assert_eq!(b.slot(5).map(|(_, u)| u), Some(true));
        assert_eq!(b.slot(6).map(|(_, u)| u), Some(true));
        assert_eq!(b.slot(7), None);
    }

    #[test]
    fn rejects_empty_or_shotless_rails() {
        let t = tables();
        let check = |s: SpellRef| {
            validate_spellbook(
                &t,
                &book([s, bolt(), bolt(), bolt(), bolt()], [bolt(), bolt()]),
            )
            .unwrap_err()
        };
        assert_eq!(
            check(spell(&[])),
            vec![SpellbookError::ModuleCount { slot: 0, count: 0 }]
        );
        assert_eq!(
            check(spell(&[MODIFIER])),
            vec![SpellbookError::MissingDelivery { slot: 0 }]
        );
        for rail in [
            [DELIVERY, TRIGGER],
            [DELIVERY, MODIFIER],
            [DELIVERY, DELIVERY],
        ] {
            let b = book(
                [spell(&rail), bolt(), bolt(), bolt(), bolt()],
                [bolt(), bolt()],
            );
            assert_eq!(validate_spellbook(&t, &b).unwrap()[0].triggers, 0);
        }
        assert_eq!(
            check(spell(&[DELIVERY; SPELL_MAX_MODULES + 1])),
            vec![
                SpellbookError::ModuleCount {
                    slot: 0,
                    count: 193
                },
                // Charge the bounded prefix plus the six other spells.
                SpellbookError::BookOverBudget {
                    pts: 1 + 191 * 6 + 6
                }
            ]
        );
    }

    #[test]
    fn any_recipe_fits_any_slot() {
        let t = tables();
        let heavy = spell(&[BIG, BIG, BIG, BIG, DELIVERY]);
        let mut b = book(
            std::array::from_fn(|_| heavy.clone()),
            [heavy.clone(), heavy],
        );
        assert_eq!(
            validate_spellbook(&t, &b),
            Err(vec![SpellbookError::BookOverBudget { pts: 175 }])
        );
        for slot in 0..4 {
            b.spells[slot] = bolt();
        }
        let costs = validate_spellbook(&t, &b).unwrap();
        assert_eq!(costs[6].pts, 25);
        assert_eq!(opener(&costs), 0);
        b.spells[0] = spell(&[ULT_MOD, DELIVERY]);
        b.ultimates[1] = bolt();
        let costs = validate_spellbook(&t, &b).unwrap();
        assert_eq!(costs[0].pts, 9);
        assert_eq!(costs[6].pts, 1);
        assert_eq!(opener(&costs), 1);
    }

    #[test]
    fn checks_material_parameters_and_utility() {
        let t = tables();
        let flask = |m: Option<MatId>| {
            SpellRef(vec![ModuleRef {
                module: FLASK,
                material: m,
            }])
        };
        assert!(
            validate_spellbook(
                &t,
                &book(
                    [flask(Some(MatId(15))), bolt(), bolt(), bolt(), bolt()],
                    [bolt(), bolt()],
                )
            )
            .is_ok()
        );
        for bad in [flask(None), flask(Some(MatId(16)))] {
            assert_eq!(
                validate_spellbook(
                    &t,
                    &book([bad, bolt(), bolt(), bolt(), bolt()], [bolt(), bolt()])
                )
                .unwrap_err(),
                vec![SpellbookError::BadMaterial { slot: 0, pos: 0 }]
            );
        }
        let mut b = book([bolt(), bolt(), bolt(), bolt(), bolt()], [bolt(), bolt()]);
        b.swift = UtilityId(9);
        assert_eq!(
            validate_spellbook(&t, &b).unwrap_err(),
            vec![SpellbookError::UnknownUtility]
        );
    }
}
