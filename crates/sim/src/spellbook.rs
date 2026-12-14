//! `validate_spellbook` (tech §3.4, `artificer-spec.md` §1–§2): one pure function used by the
//! Spellcraft UI, the harness, `content::resolve` and [`crate::Sim::new`]. Every rejection maps
//! to a visible UI error.
//!
//! It lives in `sim` (re-exported by `content`) so that `Sim::new` can refuse an invalid book
//! with `InitError::BadSpellbook` without depending on `content`.

use crate::tables::ModuleKind;
use crate::{ModuleRef, SLOTS, STANDARD_SLOTS, Spellbook, Tables};

/// At most this many modules per spell (and at least one).
pub const SPELL_MAX_MODULES: usize = 5;
/// Complexity points per standard spell (`slot 0..=4`).
pub const SPELL_MAX_PTS: u16 = 10;
/// Complexity points per Ultimate spell (`slot 5..=6`).
pub const ULTIMATE_MAX_PTS: u16 = 20;
/// Shared complexity points across the five standard spells (Ultimates are not counted).
pub const BOOK_MAX_PTS: u16 = 35;
/// Maximum cooldown in turns across standard and Ultimate spells (INV-5).
pub const MAX_COOLDOWN: u8 = 5;
/// Trigger links per spell, so a cast tree has depth ≤ 3. Not a separate validation rule: the
/// grammar (`D t D t D`) and the slot cap already bound it, which this assertion pins. If the
/// slot cap is raised, the build fails here and whoever raised it must decide whether a trigger
/// limit check is needed (tech §3.4).
pub const MAX_TRIGGERS: u8 = 2;
const _: () = assert!((SPELL_MAX_MODULES - 1) / 2 <= MAX_TRIGGERS as usize);

/// Derived per-spell cost. Cooldown is derived from `pts` and slot kind via [`spell_cooldown`],
/// never stored (tech §3.4, `artificer-spec.md` §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellCost {
    pub pts: u16,
    pub triggers: u8,
}

/// A spell's cooldown in turns, derived from its complexity points and whether it sits in an
/// Ultimate slot (`artificer-spec.md` §2):
/// - Standard (`0..=4`): 1–4 → 0, 5–6 → 1, 7–8 → 2, 9–10 → 3.
/// - Ultimate (`5..=6`): ≤ 10 → 3, 11–15 → 4, 16–20 → 5.
pub const fn spell_cooldown(pts: u16, ultimate: bool) -> u8 {
    if ultimate {
        match pts {
            0..=10 => 3,
            11..=15 => 4,
            _ => 5,
        }
    } else {
        match pts {
            0..=4 => 0,
            5..=6 => 1,
            7..=8 => 2,
            _ => 3,
        }
    }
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
/// left to the next group. Unpaired runes are dormant and still cost points.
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

/// Checks a 5+2 spellbook against `tables` (`artificer-spec.md` §1–§2): 1–5 modules per slot,
/// ≤ `SPELL_MAX_PTS` per standard slot, ≤ `ULTIMATE_MAX_PTS` per Ultimate slot, standard total
/// ≤ `BOOK_MAX_PTS`, no `ultimate_only` module in standard slots, at least one delivery,
/// material parameters from each module's allowed list, at least one 0-cooldown standard spell,
/// and a known swift utility.
///
/// Returns every error found (not just the first) so the UI can mark each slot.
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
        let Some((spell, ultimate)) = book.slot(slot) else {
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
            if !ultimate && m.ultimate_only {
                errors.push(SpellbookError::UltimateOnlyInStandardSlot { slot, pos });
            }
            cost.pts = cost.pts.saturating_add(u16::from(m.pts));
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
        let max_pts = if ultimate {
            ULTIMATE_MAX_PTS
        } else {
            SPELL_MAX_PTS
        };
        if cost.pts > max_pts {
            errors.push(SpellbookError::SpellOverBudget {
                slot,
                pts: cost.pts,
            });
        }
    }

    let book_pts = costs[..STANDARD_SLOTS]
        .iter()
        .map(|c| c.pts)
        .fold(0u16, u16::saturating_add);
    if book_pts > BOOK_MAX_PTS {
        errors.push(SpellbookError::BookOverBudget { pts: book_pts });
    }
    if !costs[..STANDARD_SLOTS]
        .iter()
        .enumerate()
        .any(|(i, c)| !book.spells[i].0.is_empty() && spell_cooldown(c.pts, false) == 0)
    {
        errors.push(SpellbookError::NoZeroCdSpell);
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
    use crate::{MatId, ModuleRef, SpellRef, ULTIMATE_SLOTS, UtilityId};

    const MODIFIER: u8 = 0; // 1 pt
    const DELIVERY: u8 = 1; // 1 pt
    const TRIGGER: u8 = 2; // 1 pt
    const BIG: u8 = 3; // modifier, 6 pts
    const FLASK: u8 = 4; // delivery taking Water (15)
    const ULT_MOD: u8 = 5; // ultimate_only modifier, 4 pts

    #[test]
    fn cooldown_follows_points_and_slot_kind() {
        let std_cds: Vec<u8> = (1..=10).map(|p| spell_cooldown(p, false)).collect();
        assert_eq!(std_cds, [0, 0, 0, 0, 1, 1, 2, 2, 3, 3]);
        let ult_cds: Vec<u8> = [1, 5, 10, 11, 15, 16, 20]
            .into_iter()
            .map(|p| spell_cooldown(p, true))
            .collect();
        assert_eq!(ult_cds, [3, 3, 3, 4, 4, 5, 5]);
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
    fn rejects_grammar_budget_and_ultimate_only_violations() {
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
            check(spell(&[BIG, BIG, DELIVERY])),
            vec![SpellbookError::SpellOverBudget { slot: 0, pts: 13 }]
        );
        assert_eq!(
            check(spell(&[ULT_MOD, DELIVERY])),
            vec![SpellbookError::UltimateOnlyInStandardSlot { slot: 0, pos: 0 }]
        );
        // Ultimate over 20 points: 4 × BIG(6) + DELIVERY(1) = 25 pts.
        let over_ult = book(
            [bolt(), bolt(), bolt(), bolt(), bolt()],
            [spell(&[BIG, BIG, BIG, BIG, DELIVERY]), bolt()],
        );
        assert_eq!(
            validate_spellbook(&t, &over_ult).unwrap_err(),
            vec![SpellbookError::SpellOverBudget { slot: 5, pts: 25 }]
        );
    }

    /// Standard spells totaling 36 exceed BOOK_MAX_PTS (35); Ultimates (up to 20 each) are not
    /// counted, so 35 + 20 + 20 = 75 passes.
    #[test]
    fn rejects_book_over_budget() {
        let ten = spell(&[BIG, MODIFIER, MODIFIER, MODIFIER, DELIVERY]);
        let nine = spell(&[BIG, MODIFIER, MODIFIER, DELIVERY]);
        let eight = spell(&[BIG, MODIFIER, DELIVERY]);
        let five = spell(&[MODIFIER, MODIFIER, MODIFIER, MODIFIER, DELIVERY]);
        let twenty = spell(&[BIG, BIG, BIG, MODIFIER, DELIVERY]);
        // 10 + 10 + 10 + 4 + 1 = 35 standard + 20 + 20 Ultimate = 75 total -> legal.
        let four = spell(&[MODIFIER, MODIFIER, MODIFIER, DELIVERY]);
        let at_cap = book(
            [ten.clone(), ten.clone(), ten.clone(), four, bolt()],
            [twenty.clone(), twenty.clone()],
        );
        let costs = validate_spellbook(&tables(), &at_cap).unwrap();
        assert_eq!(
            costs[..STANDARD_SLOTS].iter().map(|c| c.pts).sum::<u16>(),
            BOOK_MAX_PTS
        );
        assert_eq!(costs[5].pts, ULTIMATE_MAX_PTS);
        assert_eq!(costs[6].pts, ULTIMATE_MAX_PTS);
        // 10 + 10 + 9 + 5 + 2 (via 8+8+10+9+1 = 36) -> over budget by 1.
        let over = book([ten, nine, eight.clone(), eight, bolt()], [twenty, five]);
        assert_eq!(
            validate_spellbook(&tables(), &over).unwrap_err(),
            vec![SpellbookError::BookOverBudget { pts: 36 }]
        );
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

    #[test]
    fn rejects_book_with_no_zero_cd_spell() {
        let t = tables();
        // Five 5-point standard spells: 25 pts total (within 28), each has cooldown 1 (> 0).
        // Even with 1-pt Ultimates, Ultimates never have 0 cooldown so this must fail.
        let five = spell(&[MODIFIER, MODIFIER, MODIFIER, MODIFIER, DELIVERY]);
        let errs = validate_spellbook(
            &t,
            &book(
                [five.clone(), five.clone(), five.clone(), five.clone(), five],
                [bolt(), bolt()],
            ),
        );
        assert_eq!(errs.unwrap_err(), vec![SpellbookError::NoZeroCdSpell]);
    }
}
