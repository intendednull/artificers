//! Cell reaction authoring. Both the game and the reaction map expand the same loaded
//! family data against the current material tags. Expansion happens only during compilation.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sim::tables::{ReactionVerb as Verb, ReactionVerbs, SpawnAt};
use sim::{Phase, Tables};

use crate::ContentError;
use crate::schema::{CellFlag, ContentSet, Effect, FlagOp, Material, Name, Reaction, Reagent, Tag};

mod vapors;
pub use vapors::Vapor;
pub(crate) use vapors::field_rules;

pub(crate) const FILE: &str = "element-families.ron";

/// Omitted pairs stay empty. The standard compiler rounds probabilities to thresholds.
pub(crate) fn derive(set: &ContentSet) -> Result<Vec<(Reaction, ReactionVerbs)>, ContentError> {
    let (_, claims) = model(set)?;
    Ok(claims
        .into_iter()
        .map(|c| (c.rule, c.verbs.iter().copied().collect()))
        .collect())
}

/// Describe the same expansion, including inert forms and only active pairs.
pub fn describe(set: &ContentSet) -> Result<Value, String> {
    let (cells, rules) = model(set).map_err(|e| e.to_string())?;
    let mut forms: Vec<_> = cells.values().collect();
    forms.sort_by_key(|c| c.mat.id);
    Ok(json!({
        "forms": forms.into_iter().map(|c| c.describe()).collect::<Vec<_>>(),
        "rules": rules.iter().map(|claim|claim.describe(set)).collect::<Vec<_>>(),
    }))
}

/// Migration check for tests and the map generator. Only the caller embeds the old input.
/// The oracle predates verb identities, so compare every other field of every directed pair.
pub fn verify_legacy(set: &ContentSet, live: &Tables, oracle: &str) -> Result<(), String> {
    let old = crate::ron_options()
        .from_str::<Vec<Reaction>>(oracle)
        .map_err(|e| format!("reactions.ron: {e}"))?;
    let reference = crate::compile::legacy_reactions(set, old)?;
    let active = &live.reactions;
    if active.n != reference.n || active.rules.len() != reference.rules.len() {
        return Err("Reaction table dimensions differ from the migration oracle".into());
    }
    for a in &set.materials {
        for b in &set.materials {
            let (x, y) = (sim::MatId(a.id), sim::MatId(b.id));
            let mut expected = reference.get(x, y).cloned();
            let actual = active.get(x, y);
            if let (Some(rule), Some(other)) = (&mut expected, actual) {
                if other.verbs == ReactionVerbs::default() {
                    return Err(format!(
                        "Missing reaction verb for {} sampling {}",
                        a.name, b.name
                    ));
                }
                rule.verbs = other.verbs;
            }
            if actual != expected.as_ref() {
                return Err(format!(
                    "Reaction changed for {} sampling {}: expected {expected:?}, got {actual:?}",
                    a.name, b.name
                ));
            }
        }
    }
    Ok(())
}

/// Authored cell data from `element-families.ron`. Loaded independently of material tags.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Families {
    forms: Vec<Form>,
    field: vapors::Field,
    exceptions: Vec<Exception>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
struct Rate(u8);

impl From<Rate> for u8 {
    fn from(rate: Rate) -> Self {
        rate.0
    }
}

impl TryFrom<u8> for Rate {
    type Error = String;

    fn try_from(value: u8) -> Result<Self, String> {
        match value {
            1..=100 => Ok(Self(value)),
            _ => Err(format!("expected a rate in 1..=100, got {value}")),
        }
    }
}

impl Rate {
    fn probability(self) -> f64 {
        f64::from(self.0) / 100.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
enum Property {
    Hot,
    Cold,
    Douses,
    Electric,
    Flammable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Form {
    id: Name,
    #[serde(default)]
    family: Option<Name>,
    #[serde(default)]
    hotter: Option<Name>,
    #[serde(default)]
    cooler: Option<Name>,
    #[serde(default)]
    properties: Vec<Property>,
    #[serde(default)]
    rules: Vec<Response>,
}

type Spawn = (Name, SpawnAt, Rate);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Response {
    Heat(Vec<(Name, Rate)>),
    Chill(Vec<(Name, Rate)>),
    Exchange(Name, Rate),
    Corrode {
        rate: Rate,
        into: Name,
        #[serde(default)]
        spawn: Vec<Spawn>,
    },
    Ignite {
        rate: Rate,
        #[serde(default)]
        from: Vec<(Name, Rate)>,
    },
    Conduct(Rate),
    Detonate(Rate),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum ExceptionKind {
    Douse,
    Signature(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Exception {
    kind: ExceptionKind,
    a: Name,
    b: Vec<Name>,
    rate: Rate,
    #[serde(default)]
    a_becomes: Option<Name>,
    #[serde(default)]
    b_becomes: Option<Name>,
    #[serde(default)]
    spawn: Vec<Spawn>,
    #[serde(default)]
    effect: Option<Effect>,
    #[serde(default)]
    sfx: Option<Name>,
}

#[derive(Clone, Copy)]
struct Cell<'a> {
    form: &'a Form,
    mat: &'a Material,
}

type Cells<'a> = BTreeMap<&'a Name, Cell<'a>>;

fn cell<'a>(cells: &Cells<'a>, name: &Name) -> Result<Cell<'a>, String> {
    cells
        .get(name)
        .copied()
        .ok_or_else(|| format!("unknown form {}", name.0))
}

impl Cell<'_> {
    fn family(&self) -> &str {
        self.form
            .family
            .as_ref()
            .unwrap_or(&self.form.id)
            .0
            .as_str()
    }

    fn tagged(self, tag: Tag) -> bool {
        self.mat.tags.contains(&tag)
    }

    fn has(self, property: Property) -> bool {
        self.form.properties.contains(&property)
    }

    fn spark(self) -> bool {
        self.tagged(Tag::Igniter) || self.has(Property::Electric)
    }

    fn require(self, valid: bool, requirement: &str) -> Result<(), String> {
        if !valid {
            return Err(format!("{} requires {requirement}", self.mat.name));
        }
        Ok(())
    }

    fn describe(self) -> Value {
        let mut props: Vec<_> = self.mat.tags.iter().map(|tag| json!(tag)).collect();
        props.extend(self.form.properties.iter().map(|p| json!(p)));
        let mut row = json!({
            "id": self.form.id, "family": self.family(),
            "phase": self.mat.phase, "properties": props,
        });
        if let Some(id) = &self.form.hotter {
            row["hotter"] = json!(id);
        }
        if let Some(id) = &self.form.cooler {
            row["cooler"] = json!(id);
        }
        row
    }
}

fn vapor<'a>(set: &'a ContentSet, id: &Name) -> Option<&'a Vapor> {
    let key = id.0.strip_prefix("Vapor_")?;
    set.vapors
        .iter()
        .find(|v| v.element.as_deref().unwrap_or("Neutral") == key)
}

fn cells<'a>(set: &'a ContentSet, data: &'a Families) -> Result<Cells<'a>, String> {
    let mut cells = Cells::new();
    let mut ids = BTreeSet::new();
    for form in &data.forms {
        let mat = set
            .materials
            .iter()
            .find(|m| m.name == form.id.0)
            .ok_or_else(|| format!("unknown material {}", form.id.0))?;
        let c = Cell { form, mat };
        c.require(cells.insert(&form.id, c).is_none(), "a unique form")?;
        c.require(ids.insert(mat.id), "a unique material ID")?;
        for (i, p) in form.properties.iter().enumerate() {
            c.require(
                !form.properties[..i].contains(p)
                    && !(*p == Property::Flammable && c.tagged(Tag::Flammable)),
                "unique properties",
            )?;
        }
    }
    for mat in &set.materials {
        cell(&cells, &Name(mat.name.clone()))?;
    }
    if set.materials.len() != cells.len() {
        return Err("duplicate material names".into());
    }
    for &c in cells.values() {
        if let Some(id) = &c.form.family {
            c.require(cell(&cells, id)?.form.family.is_none(), "a family root")?;
        }
        for hotter in [true, false] {
            let mut seen = BTreeSet::new();
            let mut next = c;
            loop {
                c.require(seen.insert(next.mat.id), "an acyclic temperature ladder")?;
                let link = if hotter {
                    &next.form.hotter
                } else {
                    &next.form.cooler
                };
                let Some(id) = link else { break };
                if let Some(v) = vapor(set, id) {
                    c.require(
                        c.family() == v.family,
                        "a vapor link within the same family",
                    )?;
                    break;
                }
                next = cell(&cells, id)?;
                c.require(c.family() == next.family(), "a link within the same family")?;
            }
        }
    }
    Ok(cells)
}

struct Claim {
    a: u8,
    b: u8,
    rule: Reaction,
    rate: Rate,
    verbs: &'static [Verb],
    signature: Option<String>,
}

impl Claim {
    fn new(a: Cell, b: Cell, rate: Rate, verbs: &'static [Verb], sfx: Option<&str>) -> Self {
        Self {
            a: a.mat.id,
            b: b.mat.id,
            rule: Reaction {
                a: Reagent::Mat(a.form.id.clone()),
                b: Reagent::Mat(b.form.id.clone()),
                p: rate.probability(),
                a_becomes: None,
                b_becomes: None,
                a_flag: None,
                b_flag: None,
                a_aux: 0,
                b_aux: 0,
                spawn: vec![],
                effect: None,
                sfx: sfx.map(|s| Name(s.to_owned())),
            },
            rate,
            verbs,
            signature: None,
        }
    }

    fn describe(&self, set: &ContentSet) -> Value {
        let r = &self.rule;
        // Show the resulting cloud rather than the transient product cell.
        let plume = |name: &Name| {
            vapor(set, name).or_else(|| set.vapors.iter().find(|v| v.products.contains(&name.0)))
        };
        let (Reagent::Mat(a), Reagent::Mat(b)) = (&r.a, &r.b) else {
            unreachable!("claims are fully expanded")
        };
        let mut summary = Vec::new();
        for (id, product, flag, aux) in [
            (a, &r.a_becomes, r.a_flag, r.a_aux),
            (b, &r.b_becomes, r.b_flag, r.b_aux),
        ] {
            if let Some(into) = product {
                if let Some(v) = plume(into) {
                    summary.push(format!("{} releases {}", id.0, v.label));
                } else {
                    summary.push(format!("{} becomes {}", id.0, into.0));
                }
            }
            if flag == Some(FlagOp::Set(CellFlag::Burning)) {
                summary.push(format!("{} catches fire", id.0));
            }
            if aux == -1 {
                summary.push(format!("{} spends one corrosion charge", id.0));
            }
        }
        for (id, at, p) in &r.spawn {
            let position = match at {
                SpawnAt::Above => "above",
                SpawnAt::Below => "below",
                SpawnAt::Adjacent => "adjacent",
            };
            let product = plume(id).map_or(&id.0, |v| &v.label);
            summary.push(format!("{:.0}% chance of {product} {position}", p * 100.0));
        }
        if let Some(effect) = &r.effect {
            summary.push(match effect {
                Effect::Conduct => "Electricity spreads through connected conductors".into(),
                Effect::FlashFill(_) => "Fuel vapor flashes".into(),
                Effect::Explode(_) => format!(
                    "{} explodes",
                    if r.b_becomes.is_some() { &b.0 } else { &a.0 }
                ),
                Effect::Warp => "Warp".into(),
                Effect::Polymorph => "Polymorph".into(),
            });
        }
        let mut row = json!({
            "a": a, "b": b, "verbs": self.verbs, "rate": self.rate.0,
            "summary": summary.join(". ") + ".",
        });
        if let Some(name) = &self.signature {
            row["signature"] = json!(name);
        }
        row
    }
}

fn spawn(products: &[Spawn]) -> Vec<(Name, SpawnAt, f64)> {
    products
        .iter()
        .map(|(id, at, rate)| (id.clone(), *at, rate.probability()))
        .collect()
}

fn expand(cells: &Cells, data: &Families) -> Result<Vec<Claim>, String> {
    let mut claims = Vec::new();
    for &c in cells.values() {
        for response in &c.form.rules {
            let before = claims.len();
            response.apply(c, cells, &mut claims)?;
            c.require(
                claims.len() > before,
                "at least one eligible reaction partner",
            )?;
        }
    }
    for exception in &data.exceptions {
        exception.apply(cells, &mut claims)?;
    }
    Ok(claims)
}

fn model(set: &ContentSet) -> Result<(Cells<'_>, Vec<Claim>), ContentError> {
    let invalid = |message| ContentError::Invalid {
        file: FILE.into(),
        item: "cell forms".into(),
        message,
    };
    let cells = cells(set, &set.elements).map_err(invalid)?;
    let mut claims = expand(&cells, &set.elements).map_err(invalid)?;
    if claims.len() > usize::from(u16::MAX) {
        return Err(invalid("too many reaction rules".into()));
    }

    // Never let an exception silently mask a verb or another exception.
    claims.sort_by_key(|claim| (claim.a, claim.b));
    let mut last = None;
    for (i, claim) in claims.iter().enumerate() {
        let r = &claim.rule;
        if last.replace((claim.a, claim.b)) == Some((claim.a, claim.b)) {
            let (Reagent::Mat(a), Reagent::Mat(b)) = (&r.a, &r.b) else {
                return Err(invalid("unexpanded reaction".into()));
            };
            return Err(ContentError::ReactionConflict {
                a: a.0.clone(),
                b: b.0.clone(),
                first: (i - 1) as u16,
                second: i as u16,
            });
        }
        for id in r
            .a_becomes
            .iter()
            .chain(&r.b_becomes)
            .chain(r.spawn.iter().map(|p| &p.0))
        {
            if !cells.contains_key(id) && vapor(set, id).is_none() {
                return Err(ContentError::UnknownName {
                    file: FILE.into(),
                    item: format!("rule #{i} ({:?} + {:?})", r.a, r.b),
                    kind: "material",
                    name: id.0.clone(),
                });
            }
        }
    }
    Ok((cells, claims))
}

impl Response {
    fn apply(&self, c: Cell, cells: &Cells, out: &mut Vec<Claim>) -> Result<(), String> {
        match self {
            Self::Heat(sources) | Self::Chill(sources) => {
                let heating = matches!(self, Self::Heat(_));
                let target = if heating {
                    &c.form.hotter
                } else {
                    &c.form.cooler
                };
                c.require(target.is_some(), "a temperature link")?;
                for (source, rate) in sources {
                    let b = cell(cells, source)?;
                    let mut hit = if heating {
                        b.require(b.has(Property::Hot), "Hot")?;
                        let sound = c.tagged(Tag::Meltable).then_some("quench");
                        Claim::new(c, b, *rate, &[Verb::Heat], sound)
                    } else if c.has(Property::Hot) && b.has(Property::Douses) {
                        Claim::new(c, b, *rate, &[Verb::Douse, Verb::Chill], Some("quench"))
                    } else {
                        b.require(b.has(Property::Cold), "Cold")?;
                        Claim::new(c, b, *rate, &[Verb::Chill], None)
                    };
                    hit.rule.a_becomes = target.clone();
                    out.push(hit);
                }
            }
            Self::Exchange(partner, rate) => {
                let b = cell(cells, partner)?;
                c.require(
                    c.has(Property::Hot) && c.form.cooler.is_some(),
                    "Hot and a cooler form",
                )?;
                b.require(
                    b.has(Property::Douses) && b.form.hotter.is_some(),
                    "Douses and a hotter form",
                )?;
                for (a, b, left, right) in [
                    (c, b, &c.form.cooler, &b.form.hotter),
                    (b, c, &b.form.hotter, &c.form.cooler),
                ] {
                    let mut hit =
                        Claim::new(a, b, *rate, &[Verb::Heat, Verb::Chill], Some("quench"));
                    hit.rule.a_becomes = left.clone();
                    hit.rule.b_becomes = right.clone();
                    out.push(hit);
                }
            }
            Self::Corrode {
                rate,
                into,
                spawn: products,
            } => {
                c.require(c.tagged(Tag::Corrodible), "Corrodible")?;
                for &acid in cells.values().filter(|a| a.tagged(Tag::Corrosive)) {
                    let mut hit = Claim::new(acid, c, *rate, &[Verb::Corrode], Some("acid"));
                    hit.rule.a_aux = -1;
                    hit.rule.b_becomes = Some(into.clone());
                    hit.rule.spawn = spawn(products);
                    out.push(hit);
                }
            }
            Self::Ignite { rate, from } => {
                c.require(
                    c.tagged(Tag::Flammable) || c.has(Property::Flammable),
                    "Flammable",
                )?;
                let gas = c.mat.phase == Phase::Gas;
                c.require(gas || c.mat.burn.is_some(), "a burn definition")?;
                c.require(!gas || from.is_empty(), "only vapor-side flashes")?;
                for &b in cells.values() {
                    if gas && b.spark() {
                        let mut hit = Claim::new(c, b, *rate, &[Verb::Ignite], Some("gas_flash"));
                        hit.rule.effect = Some(Effect::FlashFill("gas_flash".into()));
                        out.push(hit);
                    } else if !gas && b.tagged(Tag::Igniter) {
                        let mut hit = Claim::new(c, b, *rate, &[Verb::Ignite], Some("fire"));
                        hit.rule.a_flag = Some(FlagOp::Set(CellFlag::Burning));
                        out.push(hit);
                    }
                }
                for (id, rate) in from {
                    let source = cell(cells, id)?;
                    source.require(source.tagged(Tag::Igniter), "Igniter")?;
                    let mut hit = Claim::new(source, c, *rate, &[Verb::Ignite], Some("fire"));
                    hit.rule.b_flag = Some(FlagOp::Set(CellFlag::Burning));
                    out.push(hit);
                }
            }
            Self::Conduct(rate) => {
                c.require(c.has(Property::Electric), "Electric")?;
                for &other in cells.values().filter(|m| m.tagged(Tag::Conductive)) {
                    for (a, b) in [(c, other), (other, c)] {
                        let mut hit = Claim::new(a, b, *rate, &[Verb::Conduct], Some("electric"));
                        hit.rule.effect = Some(Effect::Conduct);
                        out.push(hit);
                    }
                }
            }
            Self::Detonate(rate) => {
                c.require(c.tagged(Tag::Explosive), "Explosive")?;
                for &spark in cells.values().filter(|m| m.spark()) {
                    for (a, b) in [(c, spark), (spark, c)] {
                        let mut hit = Claim::new(a, b, *rate, &[Verb::Detonate], Some("gunpowder"));
                        let target = if a.mat.id == c.mat.id {
                            &mut hit.rule.a_becomes
                        } else {
                            &mut hit.rule.b_becomes
                        };
                        *target = Some(Name("Air".into()));
                        hit.rule.effect = Some(Effect::Explode("gunpowder_cell".into()));
                        out.push(hit);
                    }
                }
            }
        }
        Ok(())
    }
}

impl Exception {
    fn apply(&self, cells: &Cells, out: &mut Vec<Claim>) -> Result<(), String> {
        let a = cell(cells, &self.a)?;
        a.require(!self.b.is_empty(), "at least one exception partner")?;
        a.require(
            self.a_becomes.is_some()
                || self.b_becomes.is_some()
                || !self.spawn.is_empty()
                || self.effect.is_some(),
            "an exception outcome",
        )?;
        for id in &self.b {
            let b = cell(cells, id)?;
            let mut hit = match &self.kind {
                ExceptionKind::Douse => {
                    let (hot, wet, product) = if a.has(Property::Hot) {
                        (a, b, &self.b_becomes)
                    } else {
                        (b, a, &self.a_becomes)
                    };
                    hot.require(hot.has(Property::Hot), "Hot")?;
                    wet.require(wet.has(Property::Douses), "Douses")?;
                    let verbs: &'static [Verb] = if product.is_some() && *product == wet.form.hotter
                    {
                        &[Verb::Douse, Verb::Heat]
                    } else {
                        &[Verb::Douse]
                    };
                    Claim::new(a, b, self.rate, verbs, Some("quench"))
                }
                ExceptionKind::Signature(name) => {
                    a.require(!name.trim().is_empty(), "a signature name")?;
                    let mut hit = Claim::new(a, b, self.rate, &[Verb::Signature], None);
                    hit.signature = Some(name.clone());
                    hit
                }
            };
            hit.rule.a_becomes = self.a_becomes.clone();
            hit.rule.b_becomes = self.b_becomes.clone();
            hit.rule.spawn = spawn(&self.spawn);
            hit.rule.effect = self.effect.clone();
            if self.sfx.is_some() {
                hit.rule.sfx = self.sfx.clone();
            }
            out.push(hit);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
