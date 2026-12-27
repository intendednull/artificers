//! One palette card per choice of split shape, timing, trajectory or field direction.
//! The variant stays a normal module on the rail, in links and in the sim.
use super::*;

pub(super) struct Group {
    pub name: &'static str,
    pub summary: &'static str,
    pub options: &'static [(&'static str, &'static str, &'static str)],
}

const SPLIT: Group = Group {
    name: "Split",
    summary: "Choose Fan or Ring. Use + for one more ray. The rays share the spell: two have half of it each. Put Split after On Bounce to split on each rebound.",
    options: &[
        ("split", "Fan", "Spread across your aim"),
        ("split_ring", "Ring", "Spread in all directions"),
    ],
};
const FUSE: Group = Group {
    name: "Fuse",
    summary: "Short starts at 0.5s, Long at 1.5s. Both count from cast. Add Duration before Fuse for another 5s per level.",
    options: &[
        ("short_fuse", "Short", "0.5s from cast"),
        ("timed_fuse", "Long", "1.5s from cast"),
    ],
};
const FLIGHT: Group = Group {
    name: "Flight",
    summary: "Choose a straight, arcing or wind-driven path for a Ball.",
    options: &[
        ("straight", "Straight", "Ignore gravity and wind"),
        ("lob", "Lob", "Arc with 150% gravity"),
        ("weightless", "Weightless", "Drift with the wind"),
    ],
};
const WELL: Group = Group {
    name: "Gravity Well",
    summary: "Choose whether a field pulls players and projectiles in or pushes them away. Duration extends its life.",
    options: &[
        ("black_hole", "Pull", "Pull toward the center"),
        ("repulsion", "Push", "Push away from the center"),
    ],
};

pub(super) fn group(id: &str) -> Option<&'static Group> {
    static GROUPS: [Group; 4] = [SPLIT, FUSE, FLIGHT, WELL];
    GROUPS
        .iter()
        .find(|g| g.options.iter().any(|(key, ..)| *key == id))
}

/// The representative palette ID for a raw module, including choice variants.
pub fn workshop_card_id(id: &str) -> &str {
    group(id).map_or(id, |g| g.options[0].0)
}

pub fn workshop_card(m: &sim::tables::ModuleProps) -> bool {
    crate::workshop_rune(m) && workshop_card_id(&m.id) == m.id
}

pub fn variant_name(id: &str) -> Option<&'static str> {
    group(id)?
        .options
        .iter()
        .find(|(key, ..)| *key == id)
        .map(|v| v.1)
}

/// One selectable row. The key is also the stable keyboard and automation key.
pub struct RuneOption {
    pub key: String,
    pub label: String,
    pub effect: String,
    pub price: String,
    /// "Then every 7th turn", if the choice changes the wait.
    pub wait: String,
}
pub struct RuneMenu {
    pub title: String,
    pub material: bool,
    pub refund: i32,
    pub options: Vec<RuneOption>,
}

impl UiModel {
    pub(super) fn choose_variant(&mut self, key: &str) -> bool {
        let Some((m, _)) = self.selected_module() else {
            return false;
        };
        let Some(g) = group(&m.id) else { return false };
        if !g.options.iter().any(|(id, ..)| *id == key) {
            return true;
        }
        let Some(i) = self.forge.slot.map(usize::from) else {
            return true;
        };
        let w = self.forge.spell;
        let Some((spell, _)) = self.book_on_rail().slot(w) else {
            return true;
        };
        let current = split::effective_id(&self.cat.tables, &spell.0, i);
        if current == key {
            return true;
        }
        let t = self.cat.tables.clone();
        if let Some(module) = self.cat.module(key)
            && let Some((spell, _)) = self.edit_book().slot_mut(w)
        {
            if split::is_level(key) {
                split::set_shape(&t, &mut spell.0, i, module);
            } else {
                spell.0[i] = ModuleRef {
                    module,
                    material: None,
                };
            }
        }
        true
    }

    /// Use the complete recipe when pricing variants. Extra incoming rays
    /// can affect the cost of every subsequent emitter.
    pub fn rune_menu(&self) -> Option<RuneMenu> {
        if self.screen != Screen::Spellcraft
            || self.forge.trial.is_some()
            || self.cat.module("ball").is_none()
        {
            return None;
        }
        let raw = usize::from(self.forge.slot?);
        let t = &self.cat.tables;
        let rail = &self.book_on_rail().slot(self.forge.spell)?.0.0;
        let m = t.modules.get(usize::from(rail.get(raw)?.module))?;
        let cost = sim::spell_points(t, rail);
        let rest = sim::spell_cooldown_turns(t, rail);
        let wait = |trial: &[ModuleRef]| {
            let then =
                super::super::comparison::new_wait(rest, sim::spell_cooldown_turns(t, trial));
            then.unwrap_or_default()
        };
        let mut trial = rail.clone();
        let span = rail::groups(t, rail).into_iter().find(|g| g.start == raw)?;
        trial.drain(span);
        let refund = i32::from(cost) - i32::from(sim::spell_points(t, &trial));
        if let Some(emitter) = self.element_picker() {
            let title = if emitter.is_empty() {
                "Choose an element".to_owned()
            } else {
                format!("{} element", rail::label(emitter))
            };
            trial.clone_from(rail);
            let target = sim::rune_targets(t, rail);
            let ctx = context::Context {
                t,
                rail,
                targets: &target,
                active: sim::rune_activity(t, rail),
            };
            let options = m
                .materials
                .iter()
                .filter_map(|&id| {
                    let key = &t.mat(id)?.name;
                    trial[raw].material = Some(id);
                    let next = sim::spell_points(t, &trial);
                    let candidate = context::Context {
                        t,
                        rail: &trial,
                        targets: &target,
                        active: sim::rune_activity(t, &trial),
                    };
                    let active = candidate.active[raw];
                    let effect = if !active {
                        "Idle · no added effect".to_owned()
                    } else if emitter == "brush"
                        && target[raw].is_some_and(|i| {
                            rail::level(t, rail, &target, usize::from(i), "trail") > 0
                        })
                    {
                        "Paint lower edge".to_owned()
                    } else {
                        let mut effect = crate::keywords::element_effect(emitter, key).to_owned();
                        if emitter == "gas"
                            && target[raw].is_some_and(|i| {
                                ctx.material(usize::from(i), "create_terrain").is_none()
                            })
                            && let Some(residue) = crate::keywords::gas_residue(key)
                        {
                            effect.push_str(&format!(" · {residue}"));
                        }
                        effect
                    };
                    let effect =
                        if active && let Some(h) = candidate.hazard(raw, candidate.coating()) {
                            format!("{effect}\n{}", h.caption())
                        } else {
                            effect
                        };
                    Some(RuneOption {
                        key: key.clone(),
                        label: crate::keywords::material_display(key).to_owned(),
                        effect,
                        price: if next == cost {
                            String::new()
                        } else {
                            format!("{:+}", i32::from(next) - i32::from(cost))
                        },
                        wait: wait(&trial),
                    })
                })
                .collect();
            return Some(RuneMenu {
                title,
                material: true,
                refund,
                options,
            });
        }
        let g = group(&m.id)?;
        trial.clone_from(rail);
        let current = split::effective_id(t, rail, raw);
        let selected = sim::split_info(t, rail, raw);
        let options = g
            .options
            .iter()
            .filter_map(|&(key, name, effect)| {
                let module = self.cat.module(key)?;
                if split::is_level(key) {
                    split::set_shape(t, &mut trial, raw, module);
                } else {
                    trial[raw].module = module;
                }
                let effect = if let Some((1, _, _)) = selected {
                    format!("Idle · {effect}")
                } else if let Some((rays, _, _)) = selected {
                    format!("{rays} rays · {effect}")
                } else if fuse::is_fuse(key) {
                    // A pending Fuse does not yet have a target. Preview it
                    // with a temporary payload so Duration is counted now.
                    let pending = raw + 1 == trial.len() && trial.len() < SPELL_MAX_MODULES;
                    if pending {
                        trial.push(ModuleRef {
                            module: self.cat.module("ball")?,
                            material: None,
                        });
                    }
                    let duration = sim::rune_targets(t, &trial)[raw]
                        .and_then(|owner| fuse::delay(t, &trial, usize::from(owner)));
                    if pending {
                        trial.pop();
                    }
                    duration.map_or_else(|| effect.to_owned(), |s| format!("{s} from cast"))
                } else {
                    effect.into()
                };
                let next = sim::spell_points(t, &trial);
                let price = if key == current {
                    "Selected".into()
                } else if next == cost {
                    "Same cost".into()
                } else if next > cost {
                    format!("+{}", crate::fmt_pts(next - cost))
                } else {
                    format!("Refund {}", crate::fmt_pts(cost - next))
                };
                Some(RuneOption {
                    key: key.to_owned(),
                    label: name.into(),
                    effect,
                    price,
                    wait: wait(&trial),
                })
            })
            .collect();
        Some(RuneMenu {
            title: g.name.into(),
            material: false,
            refund,
            options,
        })
    }

    pub(super) fn variant_options(
        &self,
        m: &sim::tables::ModuleProps,
    ) -> Option<Vec<(String, bool)>> {
        self.cat.module("ball")?;
        let group = group(&m.id)?;
        Some(
            group
                .options
                .iter()
                .filter(|(key, ..)| self.cat.module(key).is_some())
                .map(|(key, ..)| (key.to_string(), true))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UiAction;

    fn click(m: &mut UiModel, name: &str) {
        m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(name).unwrap()));
    }
    fn choose(m: &mut UiModel, name: &str) {
        let id = ids::SELECT_CRAFT_MAT_PARAM.id();
        assert!(
            m.options(&id).contains(&(name.into(), true)),
            "missing {name}"
        );
        m.update(UiAction::Select {
            id,
            option: name.into(),
        });
    }
    fn price(m: &UiModel) -> u16 {
        sim::spell_points(&m.cat.tables, &m.forge_preview().0.spells[0].0)
    }
    fn text(m: &UiModel) -> String {
        m.view().nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()]
            .label
            .clone()
    }

    #[test]
    fn all_gas_choices_show_effects_replace_in_place_and_refund() {
        let mut m = super::super::tests::workshop();
        click(&mut m, "gas");
        let base = price(&m);
        assert!(text(&m).contains("Neutral white plume"));
        let expected = [
            ("Acid", "Corrosive conducting fog"),
            ("Slime", "Choking conducting fog"),
            ("HexOoze", "Choking conducting fog"),
            ("Water", "Hot steam"),
            ("Oil", "Combustible vapor"),
            ("Gunpowder", "Combustible vapor"),
            ("Brimstone", "Combustible vapor"),
            ("ArcaneFlux", "Lifting cloud"),
            ("Ice", "Freezing mist"),
            ("Snow", "Freezing mist"),
            ("Electricity", "Charged fog with lightning"),
            ("Fire", "Burning vapor"),
            ("Lava", "Burning vapor"),
        ];
        for (mat, description) in expected {
            click(&mut m, "element");
            let menu = m.rune_menu().unwrap();
            assert_eq!(menu.options.len(), expected.len());
            assert!(
                menu.options
                    .iter()
                    .find(|row| row.key == mat)
                    .unwrap()
                    .effect
                    .starts_with(description)
            );
            choose(&mut m, mat);
            let summary = text(&m);
            assert!(summary.contains(description), "{summary}");
            assert_eq!(m.forge_preview().0.spells[0].0.len(), 2);
            assert_eq!(price(&m), base + 2);
            assert_eq!(m.rune_menu().unwrap().refund, 2);
        }
        m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(1).unwrap()));
        assert_eq!(price(&m), base);
        assert!(text(&m).contains("Neutral white plume"));
    }

    #[test]
    fn split_tuning_preserves_shape_and_prices_the_extra_incoming_ray() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "split", "on_impact", "gas"] {
            click(&mut m, key)
        }
        let base = price(&m);
        let slot = ids::SLOT_CRAFT_RUNE.at(1).unwrap();
        let up = ids::BTN_CRAFT_TUNE_UP.id();
        let down = ids::BTN_CRAFT_TUNE_DOWN.id();
        m.update(UiAction::Click(slot.clone()));
        assert_eq!(m.rune_menu().unwrap().options.len(), 2);
        assert_eq!(m.view().nodes[&slot].value.as_deref(), Some("Fan · 2 rays"));
        for rays in 2..13 {
            let s = m.view();
            assert_eq!(
                s.nodes[&up].value,
                Some(format!("{rays} to {} rays", rays + 1))
            );
            assert!(s.nodes[&up].label.contains("2 pts"));
            m.update(UiAction::Click(up.clone()));
            assert_eq!(price(&m), base + 2 * (rays - 1));
        }
        // Only the points of the book end it.
        assert!(m.view().nodes[&up].enabled);
        choose(&mut m, "split_ring");
        assert_eq!(
            m.view().nodes[&slot].value.as_deref(),
            Some("Ring · 13 rays")
        );
        assert_eq!(price(&m), base + 22);
        assert_eq!(m.rune_menu().unwrap().refund, 24);
        assert_eq!(m.forge_preview().0.spells[0].0.len(), 15);
        m.update(UiAction::Click(down.clone()));
        assert_eq!(price(&m), base + 20);
        assert_eq!(
            m.view().nodes[&slot].value.as_deref(),
            Some("Ring · 12 rays")
        );
        m.update(UiAction::Click(slot));
        assert_eq!(price(&m), base - 2);
    }

    #[test]
    fn split_levels_keep_distinct_launch_and_rebound_controls() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "split", "bounce", "on_bounce", "split"] {
            click(&mut m, key)
        }
        m.update(UiAction::Click(ids::BTN_CRAFT_TUNE_UP.id()));
        choose(&mut m, "split_ring");
        click(&mut m, "split");
        assert_eq!(m.forge_preview().0.spells[0].0.len(), 6);
        assert!(
            text(&m).contains("2x Ball") && text(&m).contains("split into 3 rays (Ring)"),
            "{}",
            text(&m)
        );
        click(&mut m, "size_up");
        let rail = &m.forge_preview().0.spells[0].0;
        let t = &m.cat.tables;
        assert_eq!(super::rail::id(t, &rail[3]), "size_up");
        assert_eq!(sim::split_info(t, rail, 1), Some((2, false, false)));
        assert_eq!(sim::split_info(t, rail, 5), Some((3, true, true)));
        assert_eq!(sim::split_info(t, rail, 6), Some((3, true, true)));
        click(&mut m, "gas");
        let rail = &m.forge_preview().0.spells[0].0;
        assert_eq!(
            sim::split_info(&m.cat.tables, rail, 5),
            Some((3, true, false))
        );
        assert_eq!(sim::spell_shot_counts(&m.cat.tables, rail)[7], 3);
    }

    #[test]
    fn separated_split_levels_edit_together_and_keep_their_positions() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "split", "bounce"] {
            click(&mut m, key)
        }
        m.update(UiAction::Drag {
            from: ids::CARD_CRAFT_RUNE.named("split").unwrap(),
            to: ids::SLOT_CRAFT_RUNE.at(3).unwrap(),
        });
        let base = price(&m);
        choose(&mut m, "split_ring");
        let rail = &m.forge_preview().0.spells[0].0;
        let ids = rail
            .iter()
            .map(|r| super::rail::id(&m.cat.tables, r))
            .collect::<Vec<_>>();
        assert_eq!(ids, ["ball", "split_ring", "bounce", "split_ring"]);
        assert_eq!(price(&m), base);
        assert_eq!(
            sim::split_info(&m.cat.tables, rail, 1),
            Some((3, true, false))
        );
    }

    #[test]
    fn variants_occupy_one_tile_per_emission_and_flight_can_refund() {
        let mut m = super::super::tests::workshop();
        click(&mut m, "ball");
        for (group, variant) in [
            ("straight", "lob"),
            ("black_hole", "repulsion"),
            ("short_fuse", "timed_fuse"),
        ] {
            click(&mut m, group);
            let before = price(&m);
            choose(&mut m, variant);
            if group == "straight" {
                assert_eq!(price(&m) + 1, before);
            }
            let len = m.forge_preview().0.spells[0].0.len();
            click(&mut m, group);
            assert_eq!(m.forge_preview().0.spells[0].0.len(), len);
            assert_eq!(
                m.view().nodes[&ids::SELECT_CRAFT_MAT_PARAM.id()]
                    .value
                    .as_deref(),
                Some(variant)
            );
        }
        click(&mut m, "gas");
        click(&mut m, "element");
        assert!(text(&m).contains("After 1.5s"));
        assert!(text(&m).contains("Push"));
        assert_eq!(m.element_picker(), Some("gas"));
    }

    #[test]
    fn liquid_and_brush_keep_only_effective_selectors() {
        let mut m = super::super::tests::workshop();
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        let picker = ids::SELECT_CRAFT_MAT_PARAM.id();
        click(&mut m, "liquid");
        click(&mut m, "element");
        assert!(text(&m).contains("Acid Liquid"));
        m.update(UiAction::Click(slot(0)));
        assert!(!m.view().nodes.contains_key(&picker));
        click(&mut m, "element");
        choose(&mut m, "Ice");
        assert!(text(&m).contains("Water Liquid"));
        m.update(UiAction::Click(slot(0)));
        assert!(m.view().nodes.contains_key(&picker));
        click(&mut m, "brush");
        click(&mut m, "element");
        click(&mut m, "trail");
        assert!(text(&m).contains("Stone Brush") && text(&m).contains("Acid edge"));
        assert_eq!(m.forge_preview().0.spells[0].0.len(), 5);
    }

    #[test]
    fn every_emitter_and_card_price_matches_selection_and_removal() {
        let mut m = super::super::tests::workshop();
        let card_list = m
            .view()
            .nodes
            .keys()
            .filter_map(|id| {
                id.as_str()
                    .strip_prefix("card.craft.rune.")
                    .map(str::to_owned)
            })
            .collect::<Vec<_>>();
        let second = ids::SLOT_CRAFT_RUNE.at(1).unwrap();
        let mut pairs = 0;
        for emitter in ["ball", "line", "gas", "liquid", "brush"] {
            click(&mut m, emitter);
            let before = m.forge_preview().0.clone();
            let base = price(&m);
            for card in &card_list {
                let id = ids::CARD_CRAFT_RUNE.named(card).unwrap();
                let expected = m.view().nodes[&id]
                    .value
                    .as_deref()
                    .unwrap()
                    .parse::<i32>()
                    .unwrap();
                click(&mut m, card);
                assert_eq!(
                    i32::from(price(&m)) - i32::from(base),
                    expected,
                    "{emitter} {card}"
                );
                let snap = m.view();
                assert!(snap.nodes[&second].selected);
                let picker = ids::SELECT_CRAFT_MAT_PARAM.id();
                if snap.nodes.contains_key(&picker) {
                    for (key, enabled) in m.options(&picker) {
                        assert!(enabled);
                        choose(&mut m, &key);
                        let rail = &m.forge_preview().0.spells[0].0;
                        let active = sim::rune_activity(&m.cat.tables, rail)[1];
                        let snap = m.view();
                        let slot = &snap.nodes[&second];
                        assert_eq!(
                            slot.value.as_deref() != Some("Idle"),
                            active,
                            "{emitter} {card} {key}"
                        );
                        if !active {
                            assert_eq!(price(&m), base, "{emitter} {card} {key}");
                        }
                        if let Some(menu) = m.rune_menu() {
                            assert_eq!(menu.refund, i32::from(price(&m)) - i32::from(base));
                        }
                    }
                }
                m.update(UiAction::Click(second.clone()));
                assert_eq!(m.forge_preview().0, &before, "{emitter} {card}");
                pairs += 1;
            }
            m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        }
        assert_eq!(pairs, 180);
    }

    #[test]
    fn conflicts_and_pulse_cover_the_public_diagnostics() {
        let m = super::super::tests::workshop();
        let warn = |keys: &[&str]| {
            let runes = keys
                .iter()
                .map(|k| {
                    let module = m.cat.module(k).unwrap();
                    ModuleRef {
                        module,
                        material: m.cat.tables.modules[usize::from(module)]
                            .materials
                            .first()
                            .copied(),
                    }
                })
                .collect::<Vec<_>>();
            workshop_warnings(&m.cat.tables, &runes)
        };
        for keys in [
            &["line", "element", "trail"][..],
            &["ball", "duration_up"],
            &["gas", "force_up"],
            &["liquid", "force_up"],
            &["brush", "power_up"],
            &["gas", "straight"],
            &["brush", "on_bounce", "ball"],
        ] {
            assert!(!warn(keys).is_empty(), "missing warning for {keys:?}");
        }
        for keys in [
            &["line", "pulse", "ball"][..],
            &["line", "split", "split", "split", "split", "split"],
            &["ball", "black_hole", "duration_up", "force_up"],
            &["gas", "explosive", "power_up"],
            &["liquid", "carry", "force_up"],
            &["liquid", "explosive", "force_up"],
            &["liquid", "black_hole", "force_up"],
            &["brush", "trail", "element"],
            &["ball", "split", "bounce", "on_bounce", "split"],
        ] {
            assert!(warn(keys).is_empty(), "unexpected warning for {keys:?}");
        }
    }
}
