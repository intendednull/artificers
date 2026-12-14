//! `validate_spellbook` (tech §3.4, `artificer-spec.md` §1–§2): one pure function used by the
//! Spellcraft UI, the harness, `content::resolve` and [`crate::Sim::new`]. Every rejection maps
//! to a visible UI error.
//!
//! It lives in `sim` (re-exported by `content`) so that `Sim::new` can refuse an invalid book
//! with `InitError::BadSpellbook` without depending on `content`.

use crate::tables::ModuleKind;
use crate::{ModuleRef, SLOTS, Spellbook, Tables};

/// At most this many modules per spell (and at least one).
pub const SPELL_MAX_MODULES: usize = 5;
/// Legacy pre-19 budget reference for generators. No active limit per standard spell (`slot 0..=4`).
pub const SPELL_MAX_PTS: u16 = 10;
/// Legacy pre-19 budget reference for generators. No active limit per Ultimate spell (`slot 5..=6`).
pub const ULTIMATE_MAX_PTS: u16 = 20;
/// Historical generator reference. No shared budget is enforced.
pub const BOOK_MAX_PTS: u16 = 35;
/// Maximum cooldown in turns across standard and Ultimate spells (INV-5).
pub const MAX_COOLDOWN: u8 = 5;
/// Trigger links per spell, so a cast tree has depth ≤ 3. Not a separate validation rule: the
/// grammar (`D t D t D`) and the slot cap already bound it, which this assertion pins. If the
/// slot cap is raised, the build fails here and whoever raised it must decide whether a trigger
/// limit check is needed (tech §3.4).
pub const MAX_TRIGGERS: u8 = 2;
const _: () = assert!((SPELL_MAX_MODULES - 1) / 2 <= MAX_TRIGGERS as usize);

/// Active weight in pts. Cooldown is derived via [`spell_cooldown`],
/// never stored (tech §3.4, `artificer-spec.md` §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellCost {
    pub pts: u16,
    pub triggers: u8,
}

/// Every active Apex ingredient guarantees the top power tier. Idle runes
/// neither slow the spell down nor increase its direct damage ceiling.
pub fn spell_weight(tables: &Tables, rail: &[ModuleRef]) -> u16 {
    let mut weight = 0u16;
    let mut apex = false;
    for (r, target) in rail.iter().zip(rune_targets(tables, rail)) {
        if target.is_some()
            && let Some(m) = tables.modules.get(usize::from(r.module))
        {
            weight += u16::from(m.pts);
            apex |= m.ultimate_only;
        }
    }
    if apex { weight.max(9) } else { weight }
}

pub const fn is_ultimate(weight: u16) -> bool {
    weight >= 9
}

pub const fn spell_cooldown(weight: u16) -> u8 {
    match weight {
        0..=4 => 0,
        5..=6 => 1,
        7..=8 => 2,
        9..=10 => 3,
        11..=15 => 4,
        _ => 5,
    }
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
    /// 0 or more than 5 modules.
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
    /// Standard spells' combined total over [`BOOK_MAX_PTS`].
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
/// A modifier looks right. The first trigger between two shots links the shot on its
/// left to the next group. Unpaired runes are dormant and carry no weight.
pub fn rune_targets(tables: &Tables, rail: &[ModuleRef]) -> [Option<u8>; SPELL_MAX_MODULES] {
    let mut targets = [None; SPELL_MAX_MODULES];
    let mut previous = None;
    let mut pending_trigger = None;
    let mut modifiers = 0u8;
    for (i, rune) in rail.iter().take(SPELL_MAX_MODULES).enumerate() {
        let Some(m) = tables.modules.get(usize::from(rune.module)) else {
            continue;
        };
        match m.kind {
            ModuleKind::Modifier => modifiers |= 1 << i,
            ModuleKind::Trigger(_) if previous.is_some() && pending_trigger.is_none() => {
                pending_trigger = Some(i)
            }
            ModuleKind::Trigger(_) => {}
            ModuleKind::Delivery(_) => {
                if let Some(trigger) = pending_trigger.take() {
                    targets[trigger] = previous;
                }
                for (j, target) in targets.iter_mut().enumerate().take(i) {
                    if modifiers & (1 << j) != 0 {
                        *target = Some(i as u8);
                    }
                }
                modifiers = 0;
                previous = Some(i as u8);
                targets[i] = previous;
            }
        }
    }
    targets
}

/// Check each independent rail and the Swift selection. The legacy array
/// boundary carries no rules. Weight affects timing, never validity.
pub fn validate_spellbook(
    tables: &Tables,
    book: &Spellbook,
) -> Result<[SpellCost; SLOTS], Vec<SpellbookError>> {
    let mut errors = Vec::new();
    let mut costs = [SpellCost {
        pts: 0,
        triggers: 0,
    }; SLOTS];

    for (slot_idx, cost) in costs.iter_mut().enumerate() {
        let slot = slot_idx as u8; // 0..=6
        let Some((spell, _)) = book.slot(slot) else {
            continue;
        };
        let mods = &spell.0;
        if mods.is_empty() || mods.len() > SPELL_MAX_MODULES {
            errors.push(SpellbookError::ModuleCount {
                slot,
                count: mods.len().min(255) as u8,
            });
            continue;
        }
        let targets = rune_targets(tables, mods);
        let mut has_delivery = false;
        for (p, mref) in mods.iter().enumerate() {
            let pos = p as u8; // ≤ 5 positions
            let Some(m) = tables.modules.get(usize::from(mref.module)) else {
                errors.push(SpellbookError::UnknownModule { slot, pos });
                continue;
            };
            let material_ok = match mref.material {
                None => m.materials.is_empty(),
                Some(mat) => m.materials.contains(&mat),
            };
            if !material_ok {
                errors.push(SpellbookError::BadMaterial { slot, pos });
            }
            has_delivery |= matches!(m.kind, ModuleKind::Delivery(_));
            if matches!(m.kind, ModuleKind::Trigger(_)) && targets[p].is_some() {
                cost.triggers += 1;
            }
        }
        if !has_delivery {
            errors.push(SpellbookError::MissingDelivery { slot });
        }
        cost.pts = spell_weight(tables, mods);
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
            [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5]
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
            check(spell(&[DELIVERY; 6])),
            vec![SpellbookError::ModuleCount { slot: 0, count: 6 }]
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
        let costs = validate_spellbook(&t, &b).unwrap();
        assert!(costs.iter().all(|c| c.pts == 25));
        assert_eq!(opener(&costs), 0);
        b.spells[0] = spell(&[ULT_MOD, DELIVERY]);
        b.ultimates[1] = bolt();
        let costs = validate_spellbook(&t, &b).unwrap();
        assert_eq!(costs[0].pts, 9);
        assert_eq!(costs[6].pts, 1);
        assert_eq!(opener(&costs), 6);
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
