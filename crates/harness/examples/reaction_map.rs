//! Export the simulator's active reaction table. Run `cargo run -p harness --example reaction_map -- --check`.
use std::{collections::BTreeSet, fs, path::Path, sync::Arc};

use content::schema::ContentSet;
use serde_json::{Value, json};
use sim::tables::{FieldContact, ReactionProduct, ReactionVerb, VaporChannel};
use sim::{Act, Level, MatchInit, MatchMode, Sim, Tables, TickInput, WindPreset};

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

fn cloud_forms(set: &ContentSet, t: &Arc<Tables>) -> Result<Vec<Value>, String> {
    let mut clouds = Vec::with_capacity(set.vapors.len());
    for form in &set.vapors {
        let mut v = serde_json::to_value(form).map_err(|e| e.to_string())?;
        text(&v, "note")?;
        text(&v, "label")?;
        let color = text(&v, "color")?;
        if color.len() != 7
            || !color.starts_with('#')
            || !color[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(format!("Invalid color for {}", form.label));
        }
        verify_cloud(t, &v)?;
        v["id"] = json!(format!(
            "Vapor_{}",
            form.element.as_deref().unwrap_or("Neutral")
        ));
        v["phase"] = json!("Vapor");
        clouds.push(v);
    }
    Ok(clouds)
}

/// Enumerate compiled contacts. All decisions about eligibility, priority
/// and thresholds come from the same table the solver reads.
fn field_rules(t: &Tables, clouds: &[Value], rules: &mut Vec<Value>) -> Result<(), String> {
    let field = &t.reactions.field;
    let mut profiles = Vec::new();
    for cloud in clouds {
        let name = cloud["element"].as_str().unwrap_or("Air");
        let id = t
            .materials
            .iter()
            .position(|m| m.name == name)
            .ok_or("unknown Element")?;
        let form = field
            .form(sim::MatId(id as u8))
            .ok_or("missing compiled vapor")?;
        profiles.push((form, text(cloud, "id")?));
    }
    for &(from, a) in &profiles {
        let mut add = |b: &str, contact: FieldContact, neighbor: Option<VaporChannel>| {
            let summary = match contact {
                FieldContact::Warm(r) => {
                    let source = if neighbor.is_some() {
                        format!("A neighboring flame above density {}", field.flame_above)
                    } else {
                        "Heat from a sampled pixel".into()
                    };
                    let target = neighbor.unwrap_or(from.channel);
                    let description = match (r.verb, target) {
                        (ReactionVerb::Heat, _) => "boils heavy mist into steam",
                        (_, VaporChannel::Buoyant) => "ignites aether and pushes it upward",
                        _ => "ignites fuel",
                    };
                    let order = if neighbor.is_some() {
                        " A flame front spends fuel before aether, then boils heavy mist."
                    } else {
                        " Burning pixels also supply heat."
                    };
                    format!(
                        "{source} {description} when the mist exceeds density {}.{order}",
                        r.above
                    )
                }
                FieldContact::Condense(c) => format!(
                    "Every four ticks, {} units of steam can form one pixel of {} in open space beside {}. At most 32 sites are checked.",
                    c.amount,
                    t.materials[usize::from(c.into.0)].name,
                    b
                ),
                FieldContact::IgniteSurface => format!(
                    "Flame above density {} can turn a sampled fuel pixel into Fire. This contact does not directly trigger a blast.",
                    field.ignite_above
                ),
                FieldContact::Corrode => format!(
                    "At density {} or more, mist eats into the first exposed corrodible surface, up to hardness {}.",
                    field.corrode_at, field.corrode_hardness
                ),
            };
            rules
                .push(json!({"a":a,"b":b,"verbs":[contact.verb()],"summary":summary,"field":true}));
        };
        for (i, m) in t.materials.iter().enumerate() {
            if let Some(contact) = field.surface_contact(from.element, sim::MatId(i as u8)) {
                add(&m.name, contact, None);
            }
        }
        for &(to, b) in &profiles {
            if let Some(contact) = field.vapor_contact(from.element, to.element) {
                add(b, contact, Some(to.channel));
            }
        }
    }
    Ok(())
}

/// Follow each pixel replacement and spawn into the field. Expose the
/// actual recipe on the contact itself, including Acid sampling Metal.
fn outputs(t: &Tables, clouds: &[Value], rules: &mut [Value]) -> Result<(), String> {
    for row in rules {
        let material = |part: &str| {
            t.materials
                .iter()
                .position(|m| row[part] == m.name)
                .map(|i| sim::MatId(i as u8))
                .ok_or("missing material")
        };
        let rule = t
            .reactions
            .get(material("a")?, material("b")?)
            .ok_or("uncompiled pair")?;
        let mut products = Vec::new();
        for product in rule
            .a_becomes
            .into_iter()
            .chain(rule.b_becomes)
            .chain(rule.spawn.iter().map(|s| s.product))
        {
            let form = match product {
                ReactionProduct::Vapor(m) => t.reactions.field.form(m),
                ReactionProduct::Pixel(m) => t.reactions.field.product(m),
            };
            let Some(form) = form else {
                continue;
            };
            let element = &t.materials[usize::from(form.element.0)].name;
            let v = clouds
                .iter()
                .find(|v| v["element"].as_str().unwrap_or("Air") == element)
                .ok_or("missing product")?;
            if !products.contains(&v["id"]) {
                products.push(v["id"].clone());
            }
        }
        if !products.is_empty() {
            row["vapors"] = Value::Array(products);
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
    let set = content::load(&content::builtin::files()).map_err(|e| format!("{e:?}"))?;
    let t = Arc::new(content::compile(&set).map_err(|e| format!("{e:?}"))?);
    content::elements::verify_legacy(&set, &t, include_str!("../../../content/reactions.ron"))?;
    let mut map = content::elements::describe(&set)?;
    let clouds = cloud_forms(&set, &t)?;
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
    outputs(&t, &clouds, rules)?;
    field_rules(&t, &clouds, rules)?;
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
    // A single Simulations process owns all four outputs. Its private artifact
    // directory replaces the checkout, which isn't present on a play runner.
    if std::env::args().nth(1).as_deref() == Some("--record") {
        if std::env::args().nth(2).as_deref() != Some("0") {
            return Ok(());
        }
        let dir = std::path::PathBuf::from(std::env::var("JSON").unwrap());
        let (map, t) = build()?;
        for recipe in harness::replay::corpus() {
            let file = harness::replay::record(&recipe)?;
            assert_eq!(file["content_hash"], format!("{:016x}", t.content_hash));
            assert_eq!(
                harness::replay::run_with_tables(&file, t.clone(), |_| Ok(()))?,
                harness::replay::expected(&file)?
            );
            let data = serde_json::to_string(&file).unwrap() + "\n";
            fs::write(dir.join(format!("{}.json", recipe.name)), data).unwrap();
            println!("{} recorded and verified", recipe.name);
        }
        fs::write(dir.join("element-map.html"), render(&map)).unwrap();
        println!("sim {} content {:016x}", sim::SIM_VERSION, t.content_hash);
        return Ok(());
    }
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
        let products = |a: &str, b: &str| {
            &rules.iter().find(|r| r["a"] == a && r["b"] == b).unwrap()["vapors"]
        };
        assert_eq!(products("Acid", "Metal"), &json!(["Vapor_Brimstone"]));
        assert_eq!(products("Lava", "Water"), &json!(["Vapor_Water"]));
        assert_eq!(
            products("Brimstone", "Water"),
            &json!(["Vapor_Water", "Vapor_Brimstone"])
        );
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
