//! A reversible comparison of two casts. Each pair is one bag of runes
//! and two orders. The actual spellbook and its edit history stay untouched
//! while the player auditions the examples.
use super::*;
use sim::SpellRef;

#[derive(Clone, Copy, Debug)]
pub struct Ingredient {
    pub id: &'static str,
    pub material: Option<&'static str>,
    pub label: &'static str,
}

const fn rune(id: &'static str, label: &'static str) -> Ingredient {
    Ingredient {
        id,
        material: None,
        label,
    }
}

const BOLT: Ingredient = rune("spark_bolt", "Spark Bolt");
const BOMB: Ingredient = rune("lobbed_bomb", "Lobbed Bomb");
const FAN: Ingredient = rune("triple_cast", "Triple Cast");
const HIT: Ingredient = rune("on_impact", "On Impact");
const FUSE: Ingredient = rune("short_fuse", "Short Fuse");
const VESSEL: Ingredient = rune("canister", "Canister");
const WALL: Ingredient = Ingredient {
    id: "earth_pillar",
    material: Some("Crystal"),
    label: "Earth Pillar",
};
const LAVA: Ingredient = Ingredient {
    id: "brimstone_wake",
    material: Some("Lava"),
    label: "Brimstone Wake",
};

#[derive(Clone, Copy, Debug)]
pub struct Combo {
    pub title: &'static str,
    pub rule: &'static str,
    /// Elevation in degrees and power in percent. Both casts in a pair
    /// start at this exact setting, including when the first shot changes.
    pub launch: (u8, u8),
    pub result: [&'static str; 2],
    pub recipes: [&'static [Ingredient]; 2],
}

const PAIRS: &[Combo] = &[
    Combo {
        title: "Split the shot",
        launch: (4, 92),
        rule: "Triple Cast repeats the shots on its right to fill the fan.",
        result: [
            "Two bolts and a bomb share the fan.",
            "One bolt flies beside three bombs.",
        ],
        recipes: [&[FAN, BOLT, BOMB], &[BOLT, FAN, BOMB]],
    },
    Combo {
        title: "Move the fork",
        launch: (1, 92),
        rule: "Each carrier releases its payload where it hits.",
        result: [
            "Three bolts each carry a bomb.",
            "One bolt carries a three-bomb fan.",
        ],
        recipes: [&[FAN, BOLT, HIT, BOMB], &[BOLT, HIT, FAN, BOMB]],
    },
    Combo {
        title: "Raise the ruins",
        launch: (1, 90),
        rule: "Earth Pillar raises a wall of crystal. Try it first or last.",
        result: [
            "Grow crystal, then launch a bomb.",
            "Blast a crater, then grow crystal.",
        ],
        recipes: [&[WALL, HIT, BOMB], &[BOMB, HIT, WALL]],
    },
    Combo {
        title: "Light the fuse",
        launch: (49, 88),
        rule: "Brimstone Wake coats the next shot in lava. The fuse lasts 0.5s.",
        result: [
            "Trail lava with the canister.",
            "Trail lava with the delayed bomb.",
        ],
        recipes: [&[LAVA, VESSEL, FUSE, BOMB], &[VESSEL, FUSE, LAVA, BOMB]],
    },
];

impl Combo {
    fn resolve(&self, t: &sim::Tables, choice: usize) -> Option<SpellRef> {
        self.recipes
            .get(choice)?
            .iter()
            .map(|r| {
                let (index, m) = t.modules.iter().enumerate().find(|(_, m)| m.id == r.id)?;
                let material = match r.material {
                    Some(name) => Some(
                        m.materials
                            .iter()
                            .copied()
                            .find(|&mat| t.mat(mat).is_some_and(|p| p.name == name))?,
                    ),
                    None => None,
                };
                Some(ModuleRef {
                    module: u8::try_from(index).ok()?,
                    material,
                })
            })
            .collect::<Option<Vec<_>>>()
            .map(SpellRef)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Trial {
    pair: usize,
    pick: usize,
    spells: [SpellRef; 2],
    book: Spellbook,
}

impl Trial {
    fn build(t: &sim::Tables, slot: u8, pair: usize) -> Option<Self> {
        let demo = PAIRS.get(pair)?;
        let spells = [demo.resolve(t, 0)?, demo.resolve(t, 1)?];
        let mut book = t.default_spellbook.clone();
        // Reject stale examples instead of guessing at renamed ingredients.
        for spell in spells.iter().rev() {
            *book.slot_mut(slot)?.0 = spell.clone();
            sim::validate_spellbook(t, &book).ok()?;
        }
        Some(Self {
            pair,
            pick: 0,
            spells,
            book,
        })
    }

    pub(super) fn book(&self) -> &Spellbook {
        &self.book
    }
}

impl UiModel {
    pub fn combo(&self) -> Option<&'static Combo> {
        self.forge.trial.as_ref().and_then(|t| PAIRS.get(t.pair))
    }

    fn next_combo(&mut self, dir: isize) {
        let start = self.forge.trial.as_ref().map_or(-1, |x| x.pair as isize);
        for k in 1..=PAIRS.len() {
            let index = (start + dir * k as isize).rem_euclid(PAIRS.len() as isize) as usize;
            if let Some(trial) = Trial::build(&self.cat.tables, self.forge.spell, index) {
                self.forge.trial = Some(trial);
                self.forge.testbox_readout = None;
                return;
            }
        }
    }

    fn use_combo(&mut self) {
        let Some(trial) = self.forge.trial.take() else {
            return;
        };
        let f = &mut self.forge;
        let custom = f.last_custom;
        let i = usize::from(custom);
        let Some(book) = f.work.as_mut().and_then(|work| work.get_mut(i)) else {
            return;
        };
        // A preset may be open. Only change the chosen custom shortcut, never
        // copy the other six preset spells over a player's draft.
        let old = ClearSnapshot {
            selection: f.sel,
            custom,
            spell: f.spell,
            book: book.clone(),
            dirty: f.dirty[i],
            art: f.staged_looks[i].clone(),
            combo: true,
        };
        let Some((selected, _)) = book.slot_mut(f.spell) else {
            return;
        };
        *selected = trial.spells[trial.pick].clone();
        f.slot = None;
        f.sel = BookSel::Custom(custom);
        f.dirty[i] = true;
        f.util_open = false;
        f.undo_clear = Some(old);
        f.testbox_readout = None;
    }

    pub(super) fn combo_click(&mut self, id: &str) -> Vec<UiEffect> {
        match id {
            "btn.craft.combos" | "btn.combo.next" => self.next_combo(1),
            "btn.combo.prev" => self.next_combo(-1),
            "btn.combo.back" | "btn.combo.use" => {
                if id == "btn.combo.use" {
                    self.use_combo();
                }
                self.forge.trial = None;
                self.forge.testbox_readout = None;
                let op = if id == "btn.combo.use" {
                    TestboxOp::Adopt
                } else {
                    TestboxOp::Reset
                };
                return vec![UiEffect::Testbox(op)];
            }
            "btn.combo.a" | "btn.combo.b" => {
                let f = &mut self.forge;
                if let Some(t) = &mut f.trial {
                    t.pick = usize::from(id == "btn.combo.b");
                    if let Some((s, _)) = t.book.slot_mut(f.spell) {
                        *s = t.spells[t.pick].clone();
                    }
                    f.testbox_readout = None;
                    // An explicit tap always fires, including the active row.
                    return vec![UiEffect::Testbox(TestboxOp::Retry)];
                }
            }
            _ => {}
        }
        Vec::new()
    }

    pub(in crate::model) fn view_combos(&self, v: &mut View) {
        let Some(t) = &self.forge.trial else { return };
        let pair = &PAIRS[t.pair];
        let button = |label: &str| UiNode::new(Role::Button, label);
        v.put(ids::BTN_COMBO_BACK, button("Back"));
        v.put(ids::BTN_COMBO_PREV, button("Previous"));
        v.put(ids::BTN_COMBO_NEXT, button("Next"));
        let use_label = format!(
            "Use {} in Book {} · Spell {}",
            if t.pick == 0 { "A" } else { "B" },
            self.forge.last_custom + 1,
            self.forge.spell + 1
        );
        v.put(
            ids::BTN_COMBO_USE,
            button(&use_label)
                .tip("Replace just this shortcut. Undo in Spellcraft, or save to keep it."),
        );
        v.put(
            ids::READOUT_COMBO_RULE,
            UiNode::new(Role::Readout, pair.title).val(pair.rule),
        );
        for (i, id) in [ids::BTN_COMBO_A, ids::BTN_COMBO_B].into_iter().enumerate() {
            let rail = &t.spells[i].0;
            let weight = sim::spell_weight(&self.cat.tables, rail);
            let wait = wait_label(weight);
            v.put(
                id,
                button(pair.result[i]).sel(t.pick == i).val(format!(
                    "{}Weight {weight} · {wait}",
                    if sim::is_ultimate(weight) {
                        "Ultimate · "
                    } else {
                        ""
                    }
                )),
            );
        }
        v.put(
            ids::CANVAS_CRAFT_TESTBOX,
            UiNode::new(Role::Canvas, "Practice").val(
                self.forge
                    .testbox_readout
                    .as_deref()
                    .unwrap_or("Aim anywhere"),
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Catalog, UiAction};
    use std::sync::Arc;
    fn create() -> UiModel {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 0);
        m.update(UiAction::Click(ids::BTN_TITLE_SPELLCRAFT.id()));
        m
    }

    #[test]
    fn escape_preserves_a_partial_draft_and_its_undo() {
        let mut m = create();
        let old = m.active_book();
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        let partial = m.active_book();
        m.update(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        assert!(m.combo().is_some());
        assert_eq!(m.key_target("Escape"), Some(ids::BTN_COMBO_BACK.id()));
        assert!(m.key_target("Digit2").is_none());
        let effect = m.update(UiAction::Click(ids::BTN_COMBO_B.id()));
        assert!(effect.contains(&UiEffect::Testbox(TestboxOp::Retry)));
        m.update(UiAction::Key("Escape".to_owned()));
        assert!(m.combo().is_none());
        assert_eq!(m.active_book(), partial);
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.active_book(), old);
    }

    #[test]
    fn keeping_from_preset_changes_one_custom_spell_until_undo() {
        let mut m = create();
        m.update(UiAction::Click(ids::TAB_CRAFT_CUSTOM.at(2).unwrap()));
        m.forge_rename("Rain".into());
        let draft = m.active_book();
        m.update(UiAction::Click(ids::TAB_CRAFT_PRESET.at(1).unwrap()));
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(6).unwrap()));
        let preset = m.active_book();
        m.update(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        m.update(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
        m.update(UiAction::Click(ids::BTN_COMBO_B.id()));
        let mut want = draft.clone();
        *want.slot_mut(6).unwrap().0 = m.active_book().slot(6).unwrap().0.clone();
        assert_ne!(want, draft);
        let effects = m.update(UiAction::Click(ids::BTN_COMBO_USE.id()));
        assert!(
            !effects
                .iter()
                .any(|eff| matches!(eff, UiEffect::Storage(_)))
        );
        assert_eq!(m.active_book(), want);
        assert_eq!(m.forge.sel, BookSel::Custom(2));
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.active_book(), preset);
        m.update(UiAction::Click(ids::TAB_CRAFT_CUSTOM.at(2).unwrap()));
        assert_eq!(m.active_book(), draft);
        assert!(m.forge.dirty[2]);
    }
}
