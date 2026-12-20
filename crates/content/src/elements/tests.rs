use super::*;

fn shipped() -> ContentSet {
    crate::load(&crate::builtin::files()).unwrap()
}

#[test]
fn independent_derivation_matches_every_compiled_field_and_hash() {
    let mut set = shipped();
    let reference = crate::compile(&set).unwrap();
    set.reactions.clear();
    set.reactions = derive(&set).unwrap();
    let derived = crate::compile(&set).unwrap();

    assert_eq!(derived.reactions.n, 28);
    assert_eq!(derived.reactions.rules.len(), 28 * 28);
    assert_eq!(derived.reactions.rules.iter().flatten().count(), 63);
    // Compare whole rules, including absent rows, ordered by-products, flags,
    // budget deltas, effects and sounds. Report the directed pair on failure.
    for a in &set.materials {
        for b in &set.materials {
            let (x, y) = (sim::MatId(a.id), sim::MatId(b.id));
            assert_eq!(
                derived.reactions.get(x, y),
                reference.reactions.get(x, y),
                "{} sampling {}",
                a.name,
                b.name
            );
        }
    }
    assert_eq!(derived.reactions, reference.reactions);
    assert_eq!(derived.compute_content_hash(), reference.content_hash);
    assert_eq!(derived.content_hash, reference.content_hash);
    assert_eq!(derived, reference);
}

#[test]
fn map_describes_exactly_the_active_directed_pairs() {
    let mut set = shipped();
    let expected = crate::compile(&set).unwrap().reactions;
    set.reactions.clear();
    let map = describe(&set).unwrap();
    let derived = derive(&set).unwrap();
    let forms = map["forms"].as_array().unwrap();
    let rules = map["rules"].as_array().unwrap();
    assert_eq!(forms.len(), set.materials.len());
    assert_eq!(rules.len(), expected.rules.iter().flatten().count());
    for a in &set.materials {
        let form = &forms[usize::from(a.id)];
        assert_eq!(form["id"], a.name);
        assert_eq!(form["phase"], json!(a.phase));
        for tag in &a.tags {
            assert!(form["properties"].as_array().unwrap().contains(&json!(tag)));
        }
        for b in &set.materials {
            let entry = rules.iter().find(|r| r["a"] == a.name && r["b"] == b.name);
            let rule = expected.get(sim::MatId(a.id), sim::MatId(b.id));
            assert_eq!(
                entry.is_some(),
                rule.is_some(),
                "{} sampling {}",
                a.name,
                b.name
            );
            if let Some(entry) = entry {
                assert!(!entry["verbs"].as_array().unwrap().is_empty());
                assert!(entry["summary"].as_str().unwrap().len() > 1);
                let percent = entry["rate"].as_u64().unwrap();
                let raw = derived
                    .iter()
                    .find(|r| {
                        r.a == Reagent::Mat(Name(a.name.clone()))
                            && r.b == Reagent::Mat(Name(b.name.clone()))
                    })
                    .unwrap();
                assert_eq!(percent as f64 / 100.0, raw.p);
            }
        }
    }
    let by_id = |id: &str| forms.iter().find(|f| f["id"] == id).unwrap();
    assert_eq!(by_id("Ice")["family"], "Water");
    assert_eq!(by_id("Sand")["hotter"], "Crystal");
    assert_eq!(by_id("Steam")["cooler"], "Water");
    let pair = |a: &str, b: &str| rules.iter().find(|r| r["a"] == a && r["b"] == b).unwrap();
    assert_eq!(pair("Lava", "Water")["verbs"], json!(["Heat", "Chill"]));
    assert_eq!(pair("Fire", "Snow")["verbs"], json!(["Douse", "Heat"]));
    assert_eq!(pair("Wood", "Fire")["rate"], 12);
    assert_eq!(pair("Fire", "Wood")["rate"], 65);
    assert_eq!(pair("Slime", "Electricity")["signature"], "Slime burst");
}

fn reject(find: &str, replace: &str, reason: &str) {
    let text = DATA.replacen(find, replace, 1);
    assert_ne!(text, DATA);
    let set = shipped();
    let err = parse(&text)
        .and_then(|data| {
            let cells = cells(&set, &data)?;
            expand(&cells, &data).map(|_| ())
        })
        .expect_err("bad family data must fail");
    assert!(
        err.contains(reason),
        "{replace} should fail with {reason}, got {err}"
    );
}

#[test]
fn ambiguous_and_invalid_claims_fail_before_compilation() {
    reject("(Fire, 65)", "(Fire, 65), (Fire, 65)", "duplicate reaction");
    reject(
        "a: Brimstone, b: [Water]",
        "a: Electricity, b: [Metal]",
        "duplicate reaction",
    );
    reject("rate: 45", "rate: 101", "1..=100");
    reject("Above, 50", "Above, 0", "1..=100");
    reject("(Lava, 30)", "(Lava, 101)", "1..=100");
    reject("(Ember, 38)", "(Water, 38)", "Igniter");
    reject("Slime burst", "  ", "signature name");
}

#[test]
fn invalid_forms_and_ladders_fail_before_compilation() {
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
    reject("into: Air", "into: Missing", "unknown form Missing");
    reject("ToxicGas, Above", "Missing, Above", "unknown form Missing");
    reject(
        "ArcaneFlux, Electricity",
        "Flux, Electricity",
        "unknown form Flux",
    );
}
