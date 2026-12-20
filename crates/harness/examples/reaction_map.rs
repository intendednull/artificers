//! Generate the designer's offline reaction map without switching either
//! simulator path. Run `cargo run -p harness --example reaction_map -- --check`.
use std::{collections::BTreeSet, fs, path::Path, sync::Arc};

use content::schema::{ContentSet, Tag};
use serde_json::{Value, json};
use sim::{Act, Level, MatchInit, MatchMode, Sim, Tables, TickInput, WindPreset};

const CLOUDS: &str = include_str!("../../../content/vapor-forms.json");
const TEMPLATE: &str = include_str!("reactions/map.html.in");
const OUTPUT: &str = "docs/element-map.html";
const VERBS: [&str; 8] = [
    "Heat",
    "Chill",
    "Douse",
    "Corrode",
    "Conduct",
    "Ignite",
    "Detonate",
    "Signature",
];

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Missing {key} in {v}"))
}

/// Check the catalog against real casts. A new Element cannot silently
/// inherit another plume's channel or be omitted from the map.
fn verify_cloud(t: &Arc<Tables>, v: &Value) -> Result<(), String> {
    let spell = v["element"]
        .as_str()
        .map_or_else(|| "gas".to_owned(), |id| format!("gas element:{id}"));
    let mut init = MatchInit::duel(87, t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(256, 144);
    init.level.spawns = vec![(24, 84)];
    init.seats.truncate(1);
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] = content::starter::recipe(t, 0, &spell)?;
    let element = book.spells[0]
        .0
        .last()
        .and_then(|r| r.material)
        .map_or(0, |m| m.0);
    let mut world = Sim::new(t.clone(), &init).map_err(|e| format!("{spell}: {e:?}"))?;
    let mut events = Vec::new();
    for tick in 0..10 {
        world.tick(
            TickInput {
                act: (tick == 0).then_some(Act::Cast {
                    slot: 0,
                    power: 100,
                }),
                ..Default::default()
            },
            &mut events,
        );
    }
    let g = world
        .gas_snapshot()
        .ok_or_else(|| format!("{spell}: no plume"))?;
    let density = match text(v, "channel")? {
        "Neutral" => &g.neutral,
        "Fuel" => &g.miasma,
        "Heavy" => &g.brine,
        "Buoyant" => &g.ether,
        "Steam" => &g.steam,
        "Flame" => &g.flame,
        key => return Err(format!("Unknown vapor channel {key}")),
    };
    if !density
        .iter()
        .zip(&g.flavor)
        .any(|(&d, &m)| d > 0 && element == m)
    {
        return Err(format!(
            "{spell}: simulated plume disagrees with the catalog"
        ));
    }
    Ok(())
}

fn cloud_forms(set: &ContentSet, t: &Arc<Tables>, src: &str) -> Result<Vec<Value>, String> {
    let mut clouds: Vec<Value> = serde_json::from_str(src).map_err(|e| e.to_string())?;
    let names: BTreeSet<_> = set.materials.iter().map(|m| m.name.as_str()).collect();
    let elements = t
        .modules
        .iter()
        .find(|m| m.id == "element")
        .ok_or("No Element card")?;
    let mut expected: BTreeSet<_> = elements
        .materials
        .iter()
        .map(|m| t.materials[usize::from(m.0)].name.as_str())
        .collect();
    expected.insert("");
    let mut products = BTreeSet::new();
    for v in &mut clouds {
        let name = match &v["element"] {
            Value::Null => "",
            Value::String(s) if !s.is_empty() => s,
            _ => return Err("Invalid vapor element".into()),
        };
        if !expected.remove(name) || !names.contains(text(v, "family")?) {
            return Err(format!("Unknown or duplicate vapor form {name}"));
        }
        text(v, "note")?;
        text(v, "label")?;
        let color = text(v, "color")?;
        if color.len() != 7
            || !color.starts_with('#')
            || !color[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(format!("Invalid color for {name}"));
        }
        if let Some(mat) = v["settles"].as_str()
            && !names.contains(mat)
        {
            return Err(format!("Unknown residue {mat}"));
        }
        for mat in v["products"].as_array().into_iter().flatten() {
            let mat = mat.as_str().ok_or("Invalid vapor product")?;
            if !names.contains(mat) || !products.insert(mat.to_owned()) {
                return Err(format!("Unknown or duplicate product {mat}"));
            }
        }
        verify_cloud(t, v)?;
        let id = if name.is_empty() { "Neutral" } else { name };
        let id = format!("Vapor_{id}");
        v["id"] = json!(id);
        v["phase"] = json!("Vapor");
    }
    if !expected.is_empty() {
        return Err(format!("Missing vapors {expected:?}"));
    }
    if products
        .iter()
        .map(String::as_str)
        .ne(["OilVapor", "Steam", "ToxicGas"])
    {
        return Err("Vapor products differ from the reaction bridge".into());
    }
    Ok(clouds)
}

/// The bridge is still the runtime implementation. These descriptions
/// document its actual direction, sampling conditions and priority. A
/// spell event (e.g. a discharge at the nozzle) is not a contact rule.
fn field_rules(set: &ContentSet, clouds: &[Value], rules: &mut Vec<Value>) -> Result<(), String> {
    for v in clouds {
        let channel = text(v, "channel")?;
        let mut pair = |b: &str, verb: &str, summary: &str| {
            rules.push(json!({
                "a":v["id"], "b":b, "verbs":[verb], "summary":summary, "field":true
            }))
        };
        for m in &set.materials {
            let b = m.name.as_str();
            if matches!(b, "Fire" | "Lava") {
                match channel {
                    "Heavy" => pair(
                        b,
                        "Heat",
                        "A hot sample boils heavy mist above density 200 into steam.",
                    ),
                    "Fuel" => pair(
                        b,
                        "Ignite",
                        "A hot sample ignites fuel above density 80. Burning cells also supply heat.",
                    ),
                    "Buoyant" => pair(
                        b,
                        "Ignite",
                        "Above density 140, aether burns and drives a gust.",
                    ),
                    _ => {}
                }
            }
            if channel == "Steam" && b == "Ice" {
                pair(
                    b,
                    "Chill",
                    "Every four ticks, 400 units of steam can condense into one pixel of Water in open space beside Ice. At most 32 sites are checked.",
                );
            }
            if channel == "Flame" && (m.burn.is_some() || m.tags.contains(&Tag::Explosive)) {
                pair(
                    b,
                    "Ignite",
                    "A flame above density 1,100 can turn a sampled fuel pixel into Fire. This contact does not directly enqueue a blast.",
                );
            }
            if v["element"] == "Acid" && m.tags.contains(&Tag::Corrodible) && m.hardness <= 130 {
                pair(
                    b,
                    "Corrode",
                    "Dense mist erodes the exposed surface. Only the first reachable cell is sampled, up to hardness 130.",
                );
            }
        }
        if channel == "Flame" {
            for near in clouds {
                let b = text(near, "id")?;
                match text(near, "channel")? {
                    "Fuel" => pair(
                        b,
                        "Ignite",
                        "Flame above density 220 spreads to neighboring fuel above 80 and pushes outward.",
                    ),
                    "Buoyant" => pair(
                        b,
                        "Ignite",
                        "Flame above density 220 sets neighboring aether above 140 alight if no fuel takes priority.",
                    ),
                    "Heavy" => pair(
                        b,
                        "Heat",
                        "Flame above density 220 boils neighboring heavy mist above 200 into steam. Fuel and aether take priority.",
                    ),
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

fn validate(forms: &[Value], rules: &[Value]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for v in forms {
        let id = text(v, "id")?;
        if !ids.insert(id) {
            return Err(format!("Duplicate form {id}"));
        }
    }
    let mut pairs = BTreeSet::new();
    for r in rules {
        let (a, b) = (text(r, "a")?, text(r, "b")?);
        if !ids.contains(a) || !ids.contains(b) || !pairs.insert((a, b)) {
            return Err(format!("Unknown or conflicting pair {a} → {b}"));
        }
        let verbs = r["verbs"].as_array().ok_or("Missing verbs")?;
        if verbs.is_empty()
            || verbs
                .iter()
                .any(|v| !v.as_str().is_some_and(|s| VERBS.contains(&s)))
        {
            return Err(format!("Unknown reaction verb on {a} → {b}"));
        }
        text(r, "summary")?;
    }
    Ok(())
}

fn build() -> Result<(Value, Arc<Tables>), String> {
    let mut set = content::load(&content::builtin::files()).map_err(|e| format!("{e:?}"))?;
    let reference = content::compile(&set).map_err(|e| format!("{e:?}"))?;
    let mut map = content::elements::describe(&set)?;
    set.reactions = content::elements::derive(&set)?;
    let t = Arc::new(content::compile(&set).map_err(|e| format!("{e:?}"))?);
    if t.reactions != reference.reactions || t.content_hash != reference.content_hash {
        return Err("Generated rules change the compiled reaction table or content hash".into());
    }
    let clouds = cloud_forms(&set, &t, CLOUDS)?;
    let forms = map["forms"].as_array_mut().ok_or("Missing forms")?;
    if forms.len() != set.materials.len() {
        return Err("Incomplete cell catalog".into());
    }
    for f in forms.iter_mut() {
        let m = set
            .materials
            .iter()
            .find(|m| f["id"] == m.name)
            .ok_or("Unknown cell")?;
        let palette = &m.render.palette;
        f["color"] = json!(
            palette
                .get(palette.len() / 2)
                .map_or("#8D9DB3", String::as_str)
        );
        if let Some(v) = clouds.iter().find(|v| {
            v["products"]
                .as_array()
                .is_some_and(|ps| ps.contains(&f["id"]))
        }) {
            f["feeds"] = v["id"].clone();
        }
    }
    forms.extend_from_slice(&clouds);
    let rules = map["rules"].as_array_mut().ok_or("Missing reactions")?;
    let count = t.reactions.rules.iter().flatten().count();
    if count != rules.len()
        || rules.iter().any(|r| {
            let cell = |part: &str| {
                set.materials
                    .iter()
                    .find(|m| r[part] == m.name)
                    .map(|m| sim::MatId(m.id))
            };
            cell("a")
                .zip(cell("b"))
                .is_none_or(|(a, b)| t.reactions.get(a, b).is_none())
        })
    {
        return Err("Published cells do not match active ordered pairs".into());
    }
    field_rules(&set, &clouds, rules)?;
    validate(
        map["forms"].as_array().unwrap(),
        map["rules"].as_array().unwrap(),
    )?;
    map["cell_pairs"] = json!(count);
    map["sim"] = json!(sim::SIM_VERSION);
    map["content_hash"] = json!(format!("{:016x}", t.content_hash));
    map["verbs"] = json!(VERBS);
    Ok((map, t))
}

fn render(map: &Value) -> String {
    let data = map.to_string().replace('<', "\\u003c");
    TEMPLATE.replace("__REACTION_DATA__", &data)
}

fn verify_replays(t: Arc<Tables>) -> Result<(), String> {
    for recipe in harness::replay::corpus() {
        let path = root()
            .join("tests/replays")
            .join(format!("{}.json", recipe.name));
        let file: Value = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        if file["content_hash"] != format!("{:016x}", t.content_hash)
            || file["sim_version"] != sim::SIM_VERSION
        {
            return Err(format!("Stale golden replay {}", recipe.name));
        }
        let trail = harness::replay::run_with_tables(&file, t.clone(), |_| Ok(()))?;
        if trail.is_empty() || trail != harness::replay::expected(&file)? {
            return Err(format!("Changed replay trail {}", recipe.name));
        }
        eprintln!("{}: {} unchanged checkpoints", recipe.name, trail.len());
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let (map, t) = build()?;
    let forms = map["forms"].as_array().unwrap().len();
    let active = map["rules"].as_array().unwrap().len();
    eprintln!(
        "{} forms, {} directed pairs, {} active, {} inert, content hash {:016x}",
        forms,
        forms * forms,
        active,
        forms * forms - active,
        t.content_hash
    );
    match std::env::args().nth(1).as_deref() {
        Some("--json") => println!("{map}"),
        Some("--write") => {
            fs::write(root().join(OUTPUT), render(&map)).map_err(|e| e.to_string())?
        }
        Some("--check") => {
            if fs::read_to_string(root().join(OUTPUT)).map_err(|e| e.to_string())? != render(&map) {
                return Err("Regenerate docs/element-map.html with --write".into());
            }
            verify_replays(t)?;
        }
        _ => return Err("Use --write, --json or --check".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_map_covers_every_cell_and_workshop_cloud() {
        let (map, _) = build().unwrap();
        assert_eq!(map["forms"].as_array().unwrap().len(), 42);
        let rules = map["rules"].as_array().unwrap();
        let reacts = |a: &str, b: &str| rules.iter().any(|r| r["a"] == a && r["b"] == b);
        assert!(reacts("Vapor_Water", "Ice") && reacts("Vapor_ArcaneFlux", "Fire"));
        assert!(reacts("Lava", "Water") && reacts("Water", "Lava"));
        assert!(!reacts("Vapor_Electricity", "Water"));
        assert_eq!(
            fs::read_to_string(root().join(OUTPUT)).unwrap(),
            render(&map)
        );
    }

    #[test]
    fn conflicting_and_unknown_forms_are_refused() {
        let forms = [json!({"id":"a"}), json!({"id":"b"})];
        let active = json!({"a":"a","b":"b","verbs":["Heat"],"summary":"Boil"});
        assert!(validate(&forms, std::slice::from_ref(&active)).is_ok());
        assert!(validate(&forms, &[active.clone(), active.clone()]).is_err());
        assert!(validate(&forms[..1], &[active]).is_err());
    }
}
