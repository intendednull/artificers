//! `validate_spellbook` (tech §3.4): one pure function used by the Spellforge UI, the harness,
//! `content::resolve` and [`crate::Sim::new`]. Every rejection maps to a visible UI error
//! (UA §3.5).
//!
//! It lives in `sim` (re-exported by `content`) so that `Sim::new` can refuse an invalid book
//! with `InitError::BadSpellbook` without depending on `content`.

use crate::tables::ModuleKind;
use crate::{Spellbook, Tables};

/// At most this many modules per wand (and at least one).
pub const WAND_MAX_MODULES: usize = 5;
/// Complexity points per wand.
pub const WAND_MAX_PTS: u16 = 10;
/// Complexity points per book (all four wands).
pub const BOOK_MAX_PTS: u16 = 28;
/// Trigger links per wand, so a cast tree has depth ≤ 3. Not a separate validation rule: the
/// grammar (`D t D t D`) and the slot cap already bound it, which this assertion pins. If the
/// slot cap is raised, the build fails here and whoever raised it must decide whether a trigger
/// limit check is needed (tech §3.4).
pub const MAX_TRIGGERS: u8 = 2;
const _: () = assert!((WAND_MAX_MODULES - 1) / 2 <= MAX_TRIGGERS as usize);

/// Derived per-wand cost. Cooldown is derived from `pts` via [`wand_cooldown`], never stored
/// (tech §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WandCost {
    pub pts: u16,
    pub triggers: u8,
}

/// A wand's cooldown in turns, derived from its complexity points (tech §3.4):
/// 1–4 → 0, 5–6 → 1, 7–8 → 2, 9–10 → 3.
pub const fn wand_cooldown(pts: u16) -> u8 {
    match pts {
        0..=4 => 0,
        5..=6 => 1,
        7..=8 => 2,
        _ => 3,
    }
}

/// Why a spellbook is invalid. `wand` is `0..=3`. UI mapping: `WandOverBudget` →
/// `err.forge.wand_over_budget`, `BookOverBudget` → `err.forge.book_over_budget`,
/// `MissingDelivery` → `err.forge.missing_delivery`, `Grammar` → `err.forge.bad_order`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellbookError {
    /// 0 or more than 5 modules.
    ModuleCount {
        wand: u8,
        count: u8,
    },
    UnknownModule {
        wand: u8,
        slot: u8,
    },
    /// A material on a module that takes none, a missing one, or one not in its allowed list.
    BadMaterial {
        wand: u8,
        slot: u8,
    },
    WandOverBudget {
        wand: u8,
        pts: u16,
    },
    BookOverBudget {
        pts: u16,
    },
    /// A cast (the wand, or the payload after a trigger) has no delivery.
    MissingDelivery {
        wand: u8,
    },
    /// Modules out of grammar order (`Cast := Modifier* Delivery (Trigger Cast)?`): a modifier
    /// or trigger after the cast's delivery other than one trigger, a second delivery …
    Grammar {
        wand: u8,
        slot: u8,
    },
    UnknownUtility,
    /// No wand in the book has a 0-turn cooldown (`wand_cooldown(pts) == 0`, tech §3.4).
    NoZeroCdWand,
}

/// Checks a spellbook against `tables` (tech §3.4): 1–5 modules per wand, ≤ 10 points per wand,
/// ≤ 28 per book, ≤ 2 triggers, the cast grammar, material parameters from each module's allowed
/// list, and a known swift utility.
///
/// Returns every error found (not just the first) so the UI can mark each wand.
pub fn validate_spellbook(
    tables: &Tables,
    book: &Spellbook,
) -> Result<[WandCost; 4], Vec<SpellbookError>> {
    let mut errors = Vec::new();
    let mut costs = [WandCost {
        pts: 0,
        triggers: 0,
    }; 4];

    for (w, wand) in book.wands.iter().enumerate() {
        let wi = w as u8; // 4 wands
        let mods = &wand.0;
        if mods.is_empty() || mods.len() > WAND_MAX_MODULES {
            errors.push(SpellbookError::ModuleCount {
                wand: wi,
                count: mods.len().min(255) as u8,
            });
            continue;
        }
        let cost = &mut costs[w];
        // Grammar state: are we still before this cast's delivery?
        let mut before_delivery = true;
        for (s, mref) in mods.iter().enumerate() {
            let si = s as u8; // ≤ 5 slots
            let Some(m) = tables.modules.get(usize::from(mref.module)) else {
                errors.push(SpellbookError::UnknownModule { wand: wi, slot: si });
                continue;
            };
            cost.pts = cost.pts.saturating_add(u16::from(m.pts));
            let material_ok = match mref.material {
                None => m.materials.is_empty(),
                Some(mat) => m.materials.contains(&mat),
            };
            if !material_ok {
                errors.push(SpellbookError::BadMaterial { wand: wi, slot: si });
            }
            match (m.kind, before_delivery) {
                (ModuleKind::Modifier, true) => {}
                (ModuleKind::Delivery(_), true) => before_delivery = false,
                (ModuleKind::Trigger(_), false) => {
                    cost.triggers += 1;
                    before_delivery = true;
                }
                (ModuleKind::Trigger(_), true) => {
                    errors.push(SpellbookError::MissingDelivery { wand: wi })
                }
                (_, false) => errors.push(SpellbookError::Grammar { wand: wi, slot: si }),
            }
        }
        if before_delivery {
            errors.push(SpellbookError::MissingDelivery { wand: wi });
        }
        if cost.pts > WAND_MAX_PTS {
            errors.push(SpellbookError::WandOverBudget {
                wand: wi,
                pts: cost.pts,
            });
        }
    }

    let book_pts = costs.iter().map(|c| c.pts).fold(0u16, u16::saturating_add);
    if book_pts > BOOK_MAX_PTS {
        errors.push(SpellbookError::BookOverBudget { pts: book_pts });
    }
    if !costs
        .iter()
        .enumerate()
        .any(|(i, c)| !book.wands[i].0.is_empty() && wand_cooldown(c.pts) == 0)
    {
        errors.push(SpellbookError::NoZeroCdWand);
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
    use crate::{MatId, ModuleRef, UtilityId, WandRef};

    const MODIFIER: u8 = 0; // 1 pt
    const DELIVERY: u8 = 1; // 1 pt
    const TRIGGER: u8 = 2; // 1 pt
    const BIG: u8 = 3; // modifier, 6 pts

    #[test]
    fn cooldown_follows_points() {
        let cds: Vec<u8> = (1..=10).map(wand_cooldown).collect();
        assert_eq!(cds, [0, 0, 0, 0, 1, 1, 2, 2, 3, 3]);
    }
    const FLASK: u8 = 4; // delivery taking Water (15)

    fn module(kind: ModuleKind, pts: u8, materials: Vec<MatId>) -> ModuleProps {
        ModuleProps {
            id: String::new(),
            kind,
            pts,
            stats: ModuleStats::default(),
            mods: vec![],
            behaviours: vec![],
            materials,
        }
    }

    fn tables() -> Tables {
        let mut t = Tables::minimal();
        t.modules = vec![
            module(ModuleKind::Modifier, 1, vec![]),
            module(ModuleKind::Delivery(DeliveryKind::Bolt), 1, vec![]),
            module(ModuleKind::Trigger(TriggerKind::OnImpact), 1, vec![]),
            module(ModuleKind::Modifier, 6, vec![]),
            module(
                ModuleKind::Delivery(DeliveryKind::Flask),
                1,
                vec![MatId(15)],
            ),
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

    fn wand(ids: &[u8]) -> WandRef {
        WandRef(
            ids.iter()
                .map(|&m| ModuleRef {
                    module: m,
                    material: None,
                })
                .collect(),
        )
    }

    fn book(wands: [WandRef; 4]) -> Spellbook {
        Spellbook {
            name: "t".into(),
            wands,
            swift: UtilityId(0),
        }
    }

    fn bolt() -> WandRef {
        wand(&[DELIVERY])
    }

    #[test]
    fn accepts_the_full_grammar() {
        let b = book([
            wand(&[MODIFIER, DELIVERY, TRIGGER, MODIFIER, DELIVERY]),
            wand(&[DELIVERY, TRIGGER, DELIVERY, TRIGGER, DELIVERY]),
            bolt(),
            bolt(),
        ]);
        let costs = validate_spellbook(&tables(), &b).unwrap();
        assert_eq!(costs[0].pts, 5);
        assert_eq!(costs[1].triggers, 2);
    }

    #[test]
    fn rejects_grammar_and_budget_violations() {
        let t = tables();
        let check =
            |w: WandRef| validate_spellbook(&t, &book([w, bolt(), bolt(), bolt()])).unwrap_err();
        assert_eq!(
            check(wand(&[])),
            vec![SpellbookError::ModuleCount { wand: 0, count: 0 }]
        );
        assert_eq!(
            check(wand(&[MODIFIER])),
            vec![SpellbookError::MissingDelivery { wand: 0 }]
        );
        assert_eq!(
            check(wand(&[DELIVERY, TRIGGER])),
            vec![SpellbookError::MissingDelivery { wand: 0 }]
        );
        assert_eq!(
            check(wand(&[DELIVERY, MODIFIER])),
            vec![SpellbookError::Grammar { wand: 0, slot: 1 }]
        );
        assert_eq!(
            check(wand(&[DELIVERY, DELIVERY])),
            vec![SpellbookError::Grammar { wand: 0, slot: 1 }]
        );
        assert_eq!(
            check(wand(&[BIG, BIG, DELIVERY])),
            vec![SpellbookError::WandOverBudget { wand: 0, pts: 13 }]
        );
    }

    /// Three 9-point wands and a 2-point wand are each legal but sum to 29.
    #[test]
    fn rejects_book_over_budget() {
        let nine = wand(&[BIG, MODIFIER, MODIFIER, DELIVERY]);
        let errs = validate_spellbook(
            &tables(),
            &book([
                nine.clone(),
                nine.clone(),
                nine,
                wand(&[MODIFIER, DELIVERY]),
            ]),
        );
        assert_eq!(
            errs.unwrap_err(),
            vec![SpellbookError::BookOverBudget { pts: 29 }]
        );
    }

    #[test]
    fn checks_material_parameters_and_utility() {
        let t = tables();
        let flask = |m: Option<MatId>| {
            WandRef(vec![ModuleRef {
                module: FLASK,
                material: m,
            }])
        };
        assert!(
            validate_spellbook(&t, &book([flask(Some(MatId(15))), bolt(), bolt(), bolt()])).is_ok()
        );
        for bad in [flask(None), flask(Some(MatId(16)))] {
            assert_eq!(
                validate_spellbook(&t, &book([bad, bolt(), bolt(), bolt()])).unwrap_err(),
                vec![SpellbookError::BadMaterial { wand: 0, slot: 0 }]
            );
        }
        let mut b = book([bolt(), bolt(), bolt(), bolt()]);
        b.swift = UtilityId(9);
        assert_eq!(
            validate_spellbook(&t, &b).unwrap_err(),
            vec![SpellbookError::UnknownUtility]
        );
    }

    #[test]
    fn rejects_book_with_no_zero_cd_wand() {
        let t = tables();
        // Four 7-point wands: 28 pts total (within budget), each wand has cooldown 2 (> 0).
        let heavy = wand(&[BIG, DELIVERY]);
        let errs = validate_spellbook(
            &t,
            &book([heavy.clone(), heavy.clone(), heavy.clone(), heavy]),
        );
        assert_eq!(errs.unwrap_err(), vec![SpellbookError::NoZeroCdWand]);
    }
}
