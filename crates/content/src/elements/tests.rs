use super::*;
use crate::{builtin, compile, load};

const ORACLE: &str = include_str!("../../../../content/reactions.ron");

fn shipped() -> ContentSet {
    load(&builtin::files()).unwrap()
}

fn changed(find: &str, replace: &str) -> Result<ContentSet, Vec<ContentError>> {
    let mut files = builtin::files();
    let text = files.get_mut(FILE).unwrap();
    assert!(text.contains(find), "missing fixture {find}");
    *text = text.replacen(find, replace, 1);
    load(&files)
}

#[test]
fn independent_oracle_matches_every_compiled_cell_field() {
    let set = shipped();
    let live = compile(&set).unwrap();
    assert_eq!(live.reactions.n, 28);
    assert_eq!(live.reactions.rules.len(), 28 * 28);
    assert_eq!(live.reactions.rules.iter().flatten().count(), 63);
    assert_eq!(live.compute_content_hash(), live.content_hash);
    verify_legacy(&set, &live, ORACLE).unwrap();

    // A changed reference must fail even when all active pair IDs still agree.
    let altered = ORACLE.replacen("p: 0.04", "p: 0.08", 1);
    assert!(
        verify_legacy(&set, &live, &altered)
            .unwrap_err()
            .contains("Acid sampling Stone")
    );
    assert!(verify_legacy(&set, &live, "[]").is_err());
    assert!(verify_legacy(&set, &live, "broken").is_err());
}

#[test]
fn shipped_loader_requires_the_active_source_and_ignores_any_oracle() {
    let mut files = builtin::files();
    assert!(crate::SIM_FILES.contains(&FILE));
    assert!(!crate::SIM_FILES.contains(&"reactions.ron"));
    assert!(!files.contains_key("reactions.ron"));
    let live = compile(&load(&files).unwrap()).unwrap();
    files.insert("reactions.ron".into(), "deliberately invalid".into());
    assert_eq!(live, compile(&load(&files).unwrap()).unwrap());
    files.remove(FILE);
    assert!(matches!(load(&files).unwrap_err().as_slice(),
        [ContentError::MissingFile { file }] if file == FILE));
}

#[test]
fn edits_to_loaded_rates_and_material_tags_drive_gameplay_and_map() {
    let base = shipped();
    let original = compile(&base).unwrap();
    let mut edited = changed(
        "Corrode(rate: 4, into: Air)",
        "Corrode(rate: 50, into: Air)",
    )
    .unwrap();
    let id = |name: &str| sim::MatId(base.materials.iter().find(|m| m.name == name).unwrap().id);
    let (acid, stone, current) = (id("Acid"), id("Stone"), id("Electricity"));
    // Mutation after load must still affect the next compile, including tag expansion.
    edited.materials[usize::from(stone.0)]
        .tags
        .push(Tag::Conductive);
    let live = compile(&edited).unwrap();
    assert_ne!(original.content_hash, live.content_hash);
    assert_eq!(live.reactions.get(acid, stone).unwrap().p, 32768);
    for (x, y) in [(stone, current), (current, stone)] {
        assert!(original.reactions.get(x, y).is_none());
        assert_eq!(
            live.reactions.get(x, y).unwrap().verbs,
            Verb::Conduct.into()
        );
    }
    let map = describe(&edited).unwrap();
    let rules = map["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 65);
    assert!(
        rules
            .iter()
            .any(|r| r["a"] == "Acid" && r["b"] == "Stone" && r["rate"] == 50)
    );
    assert!(
        rules.iter().any(|r| r["a"] == "Stone"
            && r["b"] == "Electricity"
            && r["verbs"] == json!(["Conduct"]))
    );
    assert!(verify_legacy(&edited, &live, ORACLE).is_err());
}

fn expected_verbs(a: &str, b: &str) -> ReactionVerbs {
    use Verb::*;
    let verbs: &[Verb] = match (a, b) {
        ("Lava", "Water") | ("Water", "Lava") => &[Heat, Chill],
        ("Fire", "Water") | ("Water", "Fire") => &[Douse],
        ("Fire", "Snow") => &[Douse, Heat],
        ("Ember", "Water") => &[Douse, Chill],
        ("Steam", "Ice") => &[Chill],
        ("Sand", "Lava") | ("Ice", "Ember" | "Fire" | "Lava") | ("Snow", "Ember" | "Lava") => {
            &[Heat]
        }
        ("Acid", "Stone" | "Dirt" | "Wood" | "Ice" | "Metal") => &[Corrode],
        ("Electricity", "Water" | "Metal") | ("Water" | "Metal", "Electricity") => &[Conduct],
        ("Gunpowder", "Fire" | "Ember" | "Lava" | "Electricity")
        | ("Fire" | "Ember" | "Lava" | "Electricity", "Gunpowder") => &[Detonate],
        ("Wood" | "Oil" | "Brimstone" | "BouncyShroom", "Fire" | "Ember" | "Lava")
        | ("Fire" | "Ember" | "Lava", "Wood" | "Oil" | "Brimstone")
        | ("Fire", "BouncyShroom")
        | ("ToxicGas" | "OilVapor", "Fire" | "Ember" | "Lava" | "Electricity") => &[Ignite],
        ("Slime", "ArcaneFlux" | "Electricity") | ("Brimstone", "Water") => &[Signature],
        _ => &[],
    };
    verbs.iter().copied().collect()
}

#[test]
fn all_784_pairs_have_the_expected_verbs_and_map_rates() {
    let set = shipped();
    let live = compile(&set).unwrap();
    let map = describe(&set).unwrap();
    let forms = map["forms"].as_array().unwrap();
    let rules = map["rules"].as_array().unwrap();
    assert_eq!(forms.len(), set.materials.len());
    assert_eq!(rules.len(), 63);
    for a in &set.materials {
        let form = &forms[usize::from(a.id)];
        assert_eq!(form["id"], a.name);
        assert_eq!(form["phase"], json!(a.phase));
        for tag in &a.tags {
            assert!(form["properties"].as_array().unwrap().contains(&json!(tag)));
        }
        for b in &set.materials {
            let entry = rules.iter().find(|r| r["a"] == a.name && r["b"] == b.name);
            let rule = live.reactions.get(sim::MatId(a.id), sim::MatId(b.id));
            let verbs = expected_verbs(&a.name, &b.name);
            assert_eq!(
                rule.is_some(),
                verbs != ReactionVerbs::default(),
                "{} sampling {}",
                a.name,
                b.name
            );
            assert_eq!(entry.is_some(), rule.is_some());
            if let Some(entry) = entry {
                let rule = rule.unwrap();
                let labels: Vec<Verb> = serde_json::from_value(entry["verbs"].clone()).unwrap();
                assert_eq!(labels.len(), verbs.iter().count());
                assert_eq!(labels.into_iter().collect::<ReactionVerbs>(), verbs);
                assert_eq!(rule.verbs, verbs);
                assert!(entry["summary"].as_str().unwrap().len() > 1);
                let rate = entry["rate"].as_u64().unwrap();
                assert_eq!(((rate * 65536 + 50) / 100).min(65535), u64::from(rule.p));
            }
        }
    }
    let by_id = |id: &str| forms.iter().find(|f| f["id"] == id).unwrap();
    assert_eq!(by_id("Ice")["family"], "Water");
    assert_eq!(by_id("Sand")["hotter"], "Crystal");
    assert_eq!(by_id("Steam")["cooler"], "Water");
    let pair = |a: &str, b: &str| rules.iter().find(|r| r["a"] == a && r["b"] == b).unwrap();
    assert_eq!(pair("Wood", "Fire")["rate"], 12);
    assert_eq!(pair("Fire", "Wood")["rate"], 65);
    assert_eq!(pair("Slime", "Electricity")["signature"], "Slime burst");
}

fn reject(find: &str, replace: &str, reason: &str) {
    let err = changed(find, replace)
        .and_then(|set| compile(&set))
        .unwrap_err();
    assert!(
        err.iter()
            .any(|e| e.to_string().contains(FILE) && e.to_string().contains(reason)),
        "{replace} should fail with {reason}, got {err:?}"
    );
}

#[test]
fn ambiguous_and_invalid_claims_fail_during_load_or_compile() {
    reject("(Fire, 65)", "(Fire, 65), (Fire, 65)", "both cover");
    reject(
        "a: Brimstone, b: [Water]",
        "a: Electricity, b: [Metal]",
        "both cover",
    );
    reject("rate: 45", "rate: 101", "1..=100");
    reject("Above, 50", "Above, 0", "1..=100");
    reject("(Lava, 30)", "(Lava, 101)", "1..=100");
    reject("(Ember, 38)", "(Water, 38)", "Igniter");
    reject("Slime burst", "  ", "signature name");
    reject("sfx: slime_flux", "sfx: Missing", "unknown sfx class");
    reject(
        "Explode(\"slime_flux\")",
        "Explode(\"missing\")",
        "unknown blast",
    );
}

#[test]
fn invalid_forms_and_ladders_fail_during_load_or_compile() {
    reject("(id: Bedrock),", "", "unknown form Bedrock");
    reject(
        "(id: Bedrock),",
        "(id: Missing),",
        "unknown material Missing",
    );
    reject("(id: Bedrock),", "(id: Air),", "unique form");
    reject("family: Sand", "family: Missing", "unknown form Missing");
    reject("cooler: Stone", "cooler: Ice", "same family");
    reject("cooler: Stone", "cooler: Lava", "acyclic");
    reject("cooler: Ash, ", "", "temperature link");
    reject("into: Air", "into: Missing", "unknown material");
    reject("ToxicGas, Above", "Missing, Above", "unknown material");
    reject(
        "ArcaneFlux, Electricity",
        "Flux, Electricity",
        "unknown form Flux",
    );
}

#[test]
fn field_profiles_are_complete_unambiguous_and_gameplay_only() {
    let mut s = shipped();
    let live = compile(&s).unwrap();
    let field = &live.reactions.field;
    assert_eq!(field.forms.iter().flatten().count(), 14);
    assert_eq!(field.products.iter().flatten().count(), 3);
    let id =
        |name: &str| sim::MatId(live.materials.iter().position(|m| m.name == name).unwrap() as u8);
    for (pixel, element) in [
        ("Steam", "Water"),
        ("ToxicGas", "Brimstone"),
        ("OilVapor", "Oil"),
    ] {
        assert_eq!(
            field.product(id(pixel)).unwrap(),
            field.form(id(element)).unwrap()
        );
    }
    assert_eq!(field.product(id("Smoke")), None);
    s.vapors.reverse();
    s.vapors[0].color = "#453918".into();
    s.vapors[1].label = "Test caption".into();
    assert_eq!(live, compile(&s).unwrap());
    let mut missing = s.clone();
    missing.vapors.pop();
    assert!(compile(&missing).is_err());
    let mut ambiguous = s.clone();
    ambiguous.vapors.push(s.vapors[0].clone());
    assert!(compile(&ambiguous).is_err());
    for (name, bad) in [
        ("Water", "Steam"),
        ("Water", "OilVapor"),
        ("Brimstone", "Fire"),
        ("Oil", "Absent"),
    ] {
        let mut invalid = s.clone();
        invalid
            .vapors
            .iter_mut()
            .find(|f| f.element.as_deref() == Some(name))
            .unwrap()
            .products
            .push(bad.into());
        assert!(compile(&invalid).is_err(), "{name} accepted {bad}");
    }
    let oil = s
        .vapors
        .iter_mut()
        .find(|f| f.element.as_deref() == Some("Oil"))
        .unwrap();
    oil.settles = Some("Oil".into());
    let altered = compile(&s).unwrap();
    assert_ne!(altered.content_hash, live.content_hash);
    assert_eq!(
        altered.reactions.field.form(id("Oil")).unwrap().settles,
        Some(id("Oil"))
    );
    reject("hot: [Fire, Lava]", "hot: [Fire, Fire]", "unique hot");
    reject("(Fuel, Ignite, 80)", "(Fuel, Heat, 80)", "invalid Fuel");
    reject(
        "(Fuel, Ignite, 80)",
        "(Fuel, Ignite, 80), (Fuel, Ignite, 81)",
        "conflicting",
    );
    reject("surface: Ice", "surface: Wood", "cold surface");
    reject("ignite_above: 1100", "ignite_above: 4096", "unreachable");
    reject("into: ToxicGas", "into: Vapor_NotAForm", "unknown material");
    reject(
        "(id: Acid),",
        "(id: Acid, hotter: Vapor_Slime),",
        "same family",
    );
}

#[test]
fn ladder_can_emit_a_field_form_without_a_cell_material() {
    let s = changed(
        "(id: Acid),",
        "(id: Acid, hotter: Vapor_Acid, rules: [Heat([(Fire, 50)])]),",
    )
    .unwrap();
    let t = compile(&s).unwrap();
    let get =
        |name: &str| sim::MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8);
    let rule = t.reactions.get(get("Acid"), get("Fire")).unwrap();
    assert_eq!(rule.verbs, Verb::Heat.into());
    assert_eq!(
        rule.a_becomes,
        Some(sim::tables::ReactionProduct::Vapor(get("Acid")))
    );
    assert!(!t.materials.iter().any(|m| m.name == "Vapor_Acid"));
    let original = compile(&shipped()).unwrap();
    assert!(original.reactions.get(get("Acid"), get("Fire")).is_none());
}
