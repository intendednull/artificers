//! Read-only workshop measurements for scripts/spellcraft-guide.mjs.
//! Build each row through the same UI and compiler used by the game.
//! This runs no league matches and uses no player data.

use serde_json::{Value, json};
use sim::{ModuleRef, Tables, tables::ModuleKind};
use std::{collections::BTreeSet, sync::Arc};
use ui::{Catalog, UiAction, UiModel, ids};

fn key(t: &Tables, rune: ModuleRef) -> String {
    let mut id = t.modules[usize::from(rune.module)].id.clone();
    if let Some(mat) = rune.material {
        id.push('-');
        id.push_str(&t.mat(mat).unwrap().name);
    }
    id
}

fn material_name(name: &str) -> &str {
    match name {
        "ArcaneFlux" => "Arcane Flux",
        "BouncyShroom" => "Bouncy Shroom",
        "HexOoze" => "Hex Ooze",
        _ => name,
    }
}

fn price(t: &Tables, rail: &[ModuleRef]) -> Value {
    let cd = sim::spell_cooldown_ticks(t, rail);
    let runes = rail
        .iter()
        .map(|&r| key(t, r))
        .collect::<Vec<_>>()
        .join(".");
    json!({
        "price": sim::spell_points(t,rail), "ticks": cd, "turns": sim::cooldown_turns(cd),
        "link": format!("#spell=1.{runes}")
    })
}

// Check the entire shared spell, including where each material is attached.
fn open(cat: &Arc<Catalog>, fragment: &str, rail: &[ModuleRef]) -> UiModel {
    let mut model = UiModel::new(cat.clone(), 7);
    model.update(UiAction::TrySpell(fragment.into()));
    assert!(model.combo().is_some_and(|c| c.shared), "{fragment}");
    model.update(UiAction::Click(ids::BTN_COMBO_USE.id()));
    let (book, slot) = model.forge_preview();
    let (spell, _) = book.slot(slot).unwrap();
    assert_eq!(spell.0, rail, "{fragment}");
    model
}

fn lessons(model: &mut UiModel, cat: &Arc<Catalog>) -> (Vec<Value>, usize) {
    let mut pairs = Vec::new();
    let mut links = BTreeSet::new();
    model.update(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
    for (title, enabled) in model.options(&ids::SELECT_COMBO_LESSON.id()) {
        let pair = model.combo().unwrap();
        assert!(enabled);
        assert_eq!(title, pair.title);
        let spells = model.comparison_spells().unwrap();
        let snap = model.view();
        let mut options = Vec::new();
        for (i, button) in [ids::BTN_COMBO_A, ids::BTN_COMBO_B].into_iter().enumerate() {
            let rail = &spells[i].0;
            let mut shot = price(&cat.tables, rail);
            let fragment = shot["link"].as_str().unwrap();
            open(cat, fragment, rail);
            links.insert(fragment.to_owned());
            shot["summary"] = json!(snap.nodes[&button.id()].label);
            shot["tokens"] = Value::Array(
                pair.recipes[i]
                    .iter()
                    .map(|item| {
                        assert!(!item.idle);
                        let mut label = item.label.clone();
                        if let Some(mat) = &item.material
                            && item.id != "element"
                        {
                            label.push_str(&format!(" ({})", material_name(mat)));
                        }
                        json!({"id":item.id, "name":label})
                    })
                    .collect(),
            );
            options.push(shot);
        }
        pairs.push(json!({"title":title,"rule":pair.rule,"launch":pair.launch,"options":options}));
        model.update(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
    }
    (pairs, links.len())
}

fn measure() -> Value {
    let (tables, presets) = harness::play::content().expect("shipped content");
    let mut cat = Catalog::stub();
    cat.tables = tables;
    cat.presets = presets;
    let cat = Arc::new(cat);
    let t = &cat.tables;
    let mut model = UiModel::new(cat.clone(), 7);
    for id in [
        ids::STATION_HUB_CRAFTING.id(),
        ids::TAB_CRAFT_CUSTOM.at(0).unwrap(),
        ids::BTN_CRAFT_CLEAR_SPELL.id(),
    ] {
        model.update(UiAction::Click(id));
    }
    let palette = model.view();
    let (pairs, links) = lessons(&mut model, &cat);
    let mut cards = Vec::new();
    let mut choices = Vec::new();
    let mut emitters = Vec::new();
    let mut ball = None;
    for (i, module) in t
        .modules
        .iter()
        .enumerate()
        .filter(|(_, m)| sim::workshop_rune(m))
    {
        let id = &module.id;
        let card = ui::workshop_card_id(id);
        let label = &palette.nodes[&ids::CARD_CRAFT_RUNE.named(card).unwrap()];
        let class = match module.kind {
            ModuleKind::Delivery(_) => "Emitter",
            ModuleKind::Trigger(_) => "Trigger",
            ModuleKind::Modifier if id.ends_with("_up") => "Enhancement",
            ModuleKind::Modifier => "Modifier",
        };
        if ui::workshop_card(module) {
            cards.push(json!({"id":id,"label":label.label,"class":class,"summary":label.tooltip.as_ref().unwrap().summary}));
        }
        let mut forms = module
            .materials
            .iter()
            .copied()
            .map(Some)
            .collect::<Vec<_>>();
        if forms.is_empty() {
            forms.push(None);
        }
        for material in forms {
            let rune = ModuleRef {
                module: u8::try_from(i).unwrap(),
                material,
            };
            if id == "ball" {
                ball = Some(rune);
            }
            let mut title = label.label.clone();
            if let Some(variant) = ui::variant_name(id) {
                title.push_str(&format!(" · {variant}"));
            }
            if let Some(mat) = material {
                title.push_str(&format!(" · {}", material_name(&t.mat(mat).unwrap().name)));
            }
            let binding = json!({"id":card,"raw":id,"key":key(t,rune),"title":title,"class":class});
            if class == "Emitter" {
                emitters.push((rune, binding));
            } else {
                choices.push((rune, binding));
            }
        }
    }
    let mut grid = Vec::new();
    let mut active = 0;
    for (emitter, label) in &emitters {
        let mut rows = Vec::new();
        for (rune, choice) in &choices {
            let mut rail = vec![*emitter, *rune];
            // An unfinished trigger is always idle. Give each one the same payload.
            if choice["class"] == "Trigger" {
                rail.push(ball.unwrap());
            }
            let mut row = price(t, &rail);
            let on = sim::rune_activity(t, &rail)[1];
            let extra = sim::spell_points(t, &rail) - sim::spell_points(t, &[*emitter]);
            let warnings = ui::workshop_warnings(t, &rail);
            let why = warnings
                .first()
                .and_then(|s| s.split_once('·'))
                .map_or("", |(_, reason)| reason.trim());
            if !on {
                assert_eq!(extra, 0);
                assert!(!why.is_empty(), "missing Idle reason for {}", row["link"]);
            }
            active += usize::from(on);
            let imported = open(&cat, row["link"].as_str().unwrap(), &rail);
            let snap = imported.view();
            let tile = &snap.nodes[&ids::SLOT_CRAFT_RUNE.at(1).unwrap()];
            row["on"] = json!(on);
            row["delta"] = json!(extra);
            row["why"] = json!(why);
            row["hint"] = json!(tile.tooltip.as_ref().unwrap().summary);
            rows.push(row);
        }
        grid.push(json!({"emitter":label,"base":price(t,&[*emitter]),"rows":rows}));
    }
    let counts = (emitters.len() * choices.len(), active, links);
    let runes = choices.into_iter().map(|(_, v)| v).collect::<Vec<_>>();
    json!({"pairs":pairs,"cards":cards,"runes":runes,"grid":grid,"counts":counts,"version":sim::SIM_VERSION})
}

fn main() {
    println!("{}", measure());
}

#[test]
fn guide_opens_every_lesson_and_binding() {
    let data = measure();
    assert_eq!(data["cards"].as_array().unwrap().len(), 36);
    assert_eq!(data["pairs"].as_array().unwrap().len(), 27);
    assert_eq!(data["grid"].as_array().unwrap().len(), 25);
    assert_eq!(data["runes"].as_array().unwrap().len(), 77);
    assert_eq!(data["counts"][0], 1925);
}
