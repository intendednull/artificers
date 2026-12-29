//! `compile`: validated [`ContentSet`] → integer [`Tables`] (tech §3). Every decimal becomes
//! fixed point here, once.

use std::collections::{BTreeMap, BTreeSet};

use sim::tables::{
    AuxRole, BlastProps, Burn, CalamityProps, ContactDamage, FlagOp, FlagRules, MatProps, MatTags,
    ModuleKind, ModuleProps, ModuleStats, ReactionEffect, ReactionRule, ReactionTable,
    ReactionVerbs, SpawnRule, StainProps, StatusKind, StatusProps, Surface, UtilityKind,
    UtilityProps,
};
use sim::{
    CellFlags, FX_ONE, Fx, MatId, ModuleRef, Phase, SfxClass, SpellRef, Spellbook, Tables,
    TickStats, UtilityId,
};

use crate::ContentError;
use crate::schema::{
    self, Aux, Behaviour, CalamityDef, CellFlag, ContentSet, Effect, Name, Param, Reagent, Slot,
    SpellbookDef, StatMod, Tag,
};

/// Every status kind in `StatusKind as usize` order (`Tables::statuses` is indexed by it).
const ALL_STATUS: [StatusKind; 9] = [
    StatusKind::Wet,
    StatusKind::Oiled,
    StatusKind::Burning,
    StatusKind::Corroding,
    StatusKind::Slimed,
    StatusKind::Choking,
    StatusKind::Chilled,
    StatusKind::Shocked,
    StatusKind::Polymorphed,
];

/// Validates `set` and compiles it to [`Tables`] (tech §3), with `content_hash` filled in.
///
/// Checks, reporting every failure with its file and item:
/// - materials: ids dense from 0 (`Air`) and below `MatId::LIMIT`, unique names and glyphs,
///   lifetimes `1 <= min <= max`, `surface` on solids only, render colours `#RRGGBB`;
/// - elements: each material has one form, links stay within families, rates are in 1..=100,
///   and no two verbs or exceptions independently claim the same ordered contact;
/// - blasts, modules, utilities: unique ids, names resolve, kind-specific requirements
///   (Flask/Brush/Trail take materials, Bridge paints one);
/// - statuses and calamities: at most one row each; kinds without a row compile to an inert row;
/// - sfx classes: unique, at most `TickStats::CLASSES`;
/// - spellbooks: every book compiles and passes `validate_spellbook`; exactly one is `default`.
pub fn compile(set: &ContentSet) -> Result<Tables, Vec<ContentError>> {
    let mut c = Ctx::default();
    let materials = c.materials(set);
    if !c.errors.is_empty() {
        // Everything else resolves material names; stop before cascading errors.
        return Err(c.errors);
    }
    let sfx_classes = c.sfx(set);
    let blasts = c.blasts(set, &materials);
    let mut reactions = c.reactions(set, &materials);
    let statuses = c.statuses(set);
    let modules = c.modules(set, &materials);
    let utilities = c.utilities(set);
    let calamities = c.calamities(set);
    let flags = c.flags(set);
    if !c.errors.is_empty() {
        return Err(c.errors);
    }
    reactions.field =
        crate::elements::field_rules(set, &materials, &modules).map_err(|e| vec![e])?;
    let mut tables = Tables {
        content_hash: 0,
        piece_sets: Vec::new(),
        materials,
        reactions,
        statuses,
        modules,
        utilities,
        blasts,
        flags,
        calamities,
        sfx_classes,
        default_spellbook: Tables::minimal().default_spellbook,
    };
    let books = spellbooks(set, &tables)?;
    let defaults: Vec<usize> = (0..set.spellbooks.len())
        .filter(|&i| set.spellbooks[i].default)
        .collect();
    match defaults.as_slice() {
        [i] => tables.default_spellbook = books[*i].clone(),
        _ => {
            return Err(vec![ContentError::Invalid {
                file: "spellbooks/".into(),
                item: "default".into(),
                message: format!(
                    "exactly one spellbook must set `default: true` (found {})",
                    defaults.len()
                ),
            }]);
        }
    }
    // The RON corpus also contains pre-emitter fixtures. The playable default
    // must be the very same named book offered by the workshop, including on
    // a peer that has to substitute an invalid seat.
    if !sim::workshop_book(&tables, &tables.default_spellbook) {
        let name = &tables.default_spellbook.name;
        let invalid = |message| {
            vec![ContentError::Invalid {
                file: "workshop.json".into(),
                item: name.clone(),
                message,
            }]
        };
        tables.default_spellbook = crate::starter::books(&tables)
            .map_err(invalid)?
            .into_iter()
            .find_map(|(book, _)| (book.name == *name).then_some(book))
            .ok_or_else(|| invalid("missing default workshop book".into()))?;
    }
    tables.piece_sets = crate::pieces::compile(&tables)?;
    tables.content_hash = tables.compute_content_hash();
    Ok(tables)
}

/// Compiles the pre-built spellbooks of `set` to their wire form against `tables` (module and
/// utility ids → indices, material names → ids) and checks each with `validate_spellbook`.
pub fn spellbooks(set: &ContentSet, tables: &Tables) -> Result<Vec<Spellbook>, Vec<ContentError>> {
    let mut errors = Vec::new();
    let mut books = Vec::new();
    for def in &set.spellbooks {
        match book(def, tables) {
            Ok(b) => books.push(b),
            Err(e) => errors.extend(e),
        }
    }
    if errors.is_empty() {
        Ok(books)
    } else {
        Err(errors)
    }
}

fn book(def: &SpellbookDef, tables: &Tables) -> Result<Spellbook, Vec<ContentError>> {
    let file = format!("spellbooks/{}", def.name);
    let mut errors = Vec::new();
    let invalid = |item: String, message: String| ContentError::Invalid {
        file: file.clone(),
        item,
        message,
    };
    let unknown = |item: String, kind, name: &str| ContentError::UnknownName {
        file: file.clone(),
        item,
        kind,
        name: name.into(),
    };
    let chars = def.name.chars().count();
    if !(1..=20).contains(&chars) {
        errors.push(invalid(def.name.clone(), "name must be 1–20 chars".into()));
    }
    let compile_list =
        |defs: &[schema::SpellDef], errors: &mut Vec<ContentError>| -> Vec<SpellRef> {
            let mut out = Vec::new();
            for s in defs {
                let mut refs = Vec::new();
                for slot in &s.slots {
                    let (id, mat) = match slot {
                        Slot::Plain(id) => (id, None),
                        Slot::Bound(id, m) => (id, Some(m)),
                    };
                    let item = format!("spell {:?}", s.name);
                    let Some(module) = tables.modules.iter().position(|m| &m.id == id) else {
                        errors.push(unknown(item, "module", id));
                        continue;
                    };
                    let material = match mat {
                        None => None,
                        Some(n) => match tables.materials.iter().position(|m| m.name == n.0) {
                            Some(i) => Some(MatId(i as u8)), // < MatId::LIMIT
                            None => {
                                errors.push(unknown(item, "material", &n.0));
                                continue;
                            }
                        },
                    };
                    refs.push(ModuleRef {
                        module: module as u8, // < 256 (checked in modules())
                        material,
                    });
                }
                out.push(SpellRef(refs));
            }
            out
        };
    if def.spells.len() != sim::STANDARD_SLOTS || def.ultimates.len() != sim::ULTIMATE_SLOTS {
        errors.push(invalid(
            def.name.clone(),
            format!(
                "needs {} entries in spells and {} in ultimates, has {} + {}",
                sim::STANDARD_SLOTS,
                sim::ULTIMATE_SLOTS,
                def.spells.len(),
                def.ultimates.len()
            ),
        ));
        return Err(errors);
    }
    let spells = compile_list(&def.spells, &mut errors);
    let ultimates = compile_list(&def.ultimates, &mut errors);
    let swift = match tables.utilities.iter().position(|u| u.id == def.swift) {
        Some(i) => UtilityId(i as u8),
        None => {
            errors.push(unknown(def.name.clone(), "utility", &def.swift));
            UtilityId(0)
        }
    };
    if !errors.is_empty() {
        return Err(errors);
    }
    let Ok(spells) = <[SpellRef; sim::STANDARD_SLOTS]>::try_from(spells) else {
        return Err(vec![invalid(
            def.name.clone(),
            "needs 5 entries in spells".into(),
        )]);
    };
    let Ok(ultimates) = <[SpellRef; sim::ULTIMATE_SLOTS]>::try_from(ultimates) else {
        return Err(vec![invalid(
            def.name.clone(),
            "needs 2 entries in ultimates".into(),
        )]);
    };
    let book = Spellbook {
        name: def.name.clone(),
        spell_names: Default::default(),
        spells,
        ultimates,
        swift,
    };
    match sim::validate_spellbook(tables, &book) {
        Ok(_) => Ok(book),
        Err(es) => Err(es
            .into_iter()
            .map(|e| invalid(def.name.clone(), format!("{e:?}")))
            .collect()),
    }
}

pub(crate) fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// `0.0..=1.0` → threshold out of 65 536 (`rng & 0xFFFF < p`); `1.0` → 65 535 ("certain").
fn prob(p: f64) -> Option<u16> {
    if !(0.0..=1.0).contains(&p) {
        return None;
    }
    Some((p * 65536.0).round().min(65535.0) as u16)
}

/// px/tick → [`Fx`], rounded.
fn fx(v: f64) -> Option<Fx> {
    let f = (v * f64::from(FX_ONE)).round();
    (v.is_finite() && f.abs() <= f64::from(i32::MAX)).then_some(f as Fx)
}

fn tag_bit(t: Tag) -> MatTags {
    match t {
        Tag::Flammable => MatTags::FLAMMABLE,
        Tag::Igniter => MatTags::IGNITER,
        Tag::Conductive => MatTags::CONDUCTIVE,
        Tag::Corrosive => MatTags::CORROSIVE,
        Tag::Corrodible => MatTags::CORRODIBLE,
        Tag::Hazard => MatTags::HAZARD,
        Tag::Meltable => MatTags::MELTABLE,
        Tag::Explosive => MatTags::EXPLOSIVE,
        Tag::Slippery => MatTags::SLIPPERY,
        Tag::Bouncy => MatTags::BOUNCY,
        Tag::Anchor => MatTags::ANCHOR,
        Tag::Soft => MatTags::SOFT,
        Tag::LongWait => MatTags::LONG_WAIT,
    }
}

fn flag(f: CellFlag) -> CellFlags {
    match f {
        CellFlag::Burning => CellFlags::BURNING,
        CellFlag::Charged => CellFlags::CHARGED,
    }
}

fn flag_op(op: schema::FlagOp) -> FlagOp {
    match op {
        schema::FlagOp::Set(f) => FlagOp::Set(flag(f)),
        schema::FlagOp::Clear(f) => FlagOp::Clear(flag(f)),
    }
}

/// Build an oracle with its own tag expansion. No active family rules enter this path.
pub(crate) fn legacy_reactions(
    set: &ContentSet,
    legacy: Vec<schema::Reaction>,
) -> Result<ReactionTable, String> {
    let mut c = Ctx::default();
    let materials = c.materials(set);
    if !c.errors.is_empty() {
        return Err(format!("{:?}", c.errors));
    }
    c.sfx(set);
    c.blasts(set, &materials);
    let rows = legacy
        .into_iter()
        .map(|r| (r, ReactionVerbs::default()))
        .collect();
    let table = c.reaction_table("reactions.ron", rows, &materials);
    match c.errors.first() {
        Some(error) => Err(error.to_string()),
        None => Ok(table),
    }
}

#[derive(Default)]
struct Ctx {
    errors: Vec<ContentError>,
    mats: BTreeMap<String, MatId>,
    blasts: BTreeMap<String, u8>,
    sfx: BTreeMap<String, SfxClass>,
}

impl Ctx {
    fn invalid(&mut self, file: &str, item: impl Into<String>, message: impl Into<String>) {
        self.errors.push(ContentError::Invalid {
            file: file.into(),
            item: item.into(),
            message: message.into(),
        });
    }

    fn unknown(&mut self, file: &str, item: impl Into<String>, kind: &'static str, name: &str) {
        self.errors.push(ContentError::UnknownName {
            file: file.into(),
            item: item.into(),
            kind,
            name: name.into(),
        });
    }

    fn mat(&mut self, file: &str, item: &str, name: &Name) -> Option<MatId> {
        let id = self.mats.get(&name.0).copied();
        if id.is_none() {
            self.unknown(file, item, "material", &name.0);
        }
        id
    }

    fn product(
        &mut self,
        file: &str,
        item: &str,
        name: &Name,
    ) -> Option<sim::tables::ReactionProduct> {
        use sim::tables::ReactionProduct;
        if let Some(vapor) = name.0.strip_prefix("Vapor_") {
            if vapor == "Neutral" {
                return Some(ReactionProduct::Vapor(MatId::AIR));
            }
            self.mat(file, item, &Name(vapor.into()))
                .map(ReactionProduct::Vapor)
        } else {
            self.mat(file, item, name).map(ReactionProduct::Pixel)
        }
    }

    fn blast(&mut self, file: &str, item: &str, name: &str) -> Option<u8> {
        let b = self.blasts.get(name).copied();
        if b.is_none() {
            self.unknown(file, item, "blast", name);
        }
        b
    }

    // -- materials.ron ------------------------------------------------------------------------

    fn materials(&mut self, set: &ContentSet) -> Vec<MatProps> {
        const F: &str = "materials.ron";
        let n = set.materials.len();
        if n == 0 || n > usize::from(MatId::LIMIT) {
            self.invalid(
                F,
                "materials",
                format!("need 1..={} materials, have {n}", MatId::LIMIT),
            );
            return Vec::new();
        }
        let mut by_id: Vec<Option<&schema::Material>> = vec![None; n];
        let mut glyphs = BTreeSet::new();
        for m in &set.materials {
            match by_id.get_mut(usize::from(m.id)) {
                Some(slot @ None) => *slot = Some(m),
                Some(Some(_)) => self.invalid(F, &m.name, format!("duplicate id {}", m.id)),
                None => self.invalid(
                    F,
                    &m.name,
                    format!("id {} leaves a gap (ids must be 0..{n})", m.id),
                ),
            }
            if self.mats.insert(m.name.clone(), MatId(m.id)).is_some() {
                self.invalid(F, &m.name, "duplicate name");
            }
            let g = m.glyph.as_bytes();
            if g.len() != 1 || !g[0].is_ascii_graphic() {
                self.invalid(
                    F,
                    &m.name,
                    format!("glyph {:?} must be one printable ASCII char", m.glyph),
                );
            } else if !glyphs.insert(g[0]) {
                self.invalid(F, &m.name, format!("duplicate glyph {:?}", m.glyph));
            }
            if m.surface.is_some() && m.phase != Phase::Solid {
                self.invalid(F, &m.name, "surface is for solids only");
            }
            let r = &m.render;
            if r.palette.is_empty() && r.alpha > 0 {
                self.invalid(F, &m.name, "render.palette is empty");
            }
            for c in r.palette.iter().chain(r.glow.as_ref()) {
                if !is_hex_color(c) {
                    self.invalid(F, &m.name, format!("colour {c:?} is not #RRGGBB"));
                }
            }
            if r.alpha > 100 || r.emissive > 100 {
                self.invalid(
                    F,
                    &m.name,
                    "render.alpha and render.emissive are percentages",
                );
            }
        }
        if !self.errors.is_empty() {
            return Vec::new();
        }
        if set.materials.iter().any(|m| m.id == 0 && m.name != "Air") {
            self.invalid(F, "id 0", "material 0 must be Air");
        }
        let mut out = Vec::with_capacity(n);
        for m in by_id.into_iter().flatten() {
            let aux = match &m.aux {
                Aux::None => AuxRole::None,
                Aux::Budget(b) => AuxRole::Budget(*b),
                Aux::Decay(p, exp) => {
                    let p = prob(*p).unwrap_or_else(|| {
                        self.invalid(F, &m.name, "decay p must be in 0.0..=1.0");
                        0
                    });
                    if p == 0 {
                        self.invalid(F, &m.name, "decay p rounds to 0 (never expires)");
                    }
                    let on_expire = self.mat(F, &m.name, exp).unwrap_or(MatId::AIR);
                    AuxRole::Decay { p, on_expire }
                }
                Aux::Lifetime(min, max, exp) => {
                    if *min == 0 || min > max {
                        self.invalid(F, &m.name, "lifetime needs 1 <= min <= max");
                    }
                    let on_expire = self.mat(F, &m.name, exp).unwrap_or(MatId::AIR);
                    AuxRole::Lifetime {
                        min: *min,
                        max: *max,
                        on_expire,
                    }
                }
            };
            let rubble = m.rubble.as_ref().and_then(|r| self.mat(F, &m.name, r));
            let burn = m.burn.as_ref().map(|b| self.burn(&m.name, b));
            // One aux, one owner (tech §2.3): burn and charge timers live in `aux`.
            let conductive = m.tags.contains(&Tag::Conductive);
            if burn.is_some() && conductive {
                self.invalid(
                    F,
                    &m.name,
                    "a material cannot both burn and be Conductive (both timers use aux)",
                );
            }
            if (burn.is_some() || conductive) && m.aux != Aux::None {
                self.invalid(
                    F,
                    &m.name,
                    "a burnable or Conductive material must have aux: None (its timer uses aux)",
                );
            }
            out.push(MatProps {
                name: m.name.clone(),
                glyph: m.glyph.as_bytes().first().copied().unwrap_or(b'?'),
                phase: m.phase,
                density: m.density,
                flow: m.flow,
                wind: m.wind,
                hardness: m.hardness,
                tags: m.tags.iter().fold(MatTags::empty(), |t, &g| t | tag_bit(g)),
                aux,
                surface: m.surface.map(|s| Surface {
                    friction: s.friction,
                    bounce: s.bounce,
                }),
                stain: m.stain.map(|s| StainProps {
                    kind: s.kind,
                    rate: s.rate,
                }),
                contact_damage: m.contact_damage.map(|d| ContactDamage {
                    per_tick: d.per_tick,
                    kind: d.kind,
                }),
                rubble,
                burn,
                collapses: m.collapses,
                keep_out: m.keep_out,
                obs_priority: m.obs.priority,
            });
        }
        // Spec §3.1: `rubble` must resolve to a Powder material (checked at load time).
        for i in 0..out.len() {
            if let Some(r) = out[i].rubble
                && out
                    .get(usize::from(r.0))
                    .is_some_and(|rp| rp.phase != Phase::Powder)
            {
                let item = out[i].name.clone();
                self.invalid(F, item, "rubble material must have phase Powder");
            }
        }
        out
    }

    fn burn(&mut self, item: &str, b: &schema::BurnDef) -> Burn {
        const F: &str = "materials.ron";
        let (ticks_min, ticks_max) = b.ticks;
        if ticks_min == 0 || ticks_min > ticks_max {
            self.invalid(F, item, "burn ticks need 1 <= min <= max");
        }
        let becomes = self.mat(F, item, &b.becomes).unwrap_or(MatId::AIR);
        let flame_p = prob(b.flame).unwrap_or_else(|| {
            self.invalid(F, item, "burn flame must be in 0.0..=1.0");
            0
        });
        let (smoke, smoke_p) = match &b.smoke {
            None => (None, 0),
            Some((n, p)) => {
                let p = prob(*p).unwrap_or_else(|| {
                    self.invalid(F, item, "burn smoke chance must be in 0.0..=1.0");
                    0
                });
                (self.mat(F, item, n), p)
            }
        };
        Burn {
            ticks_min,
            ticks_max,
            becomes,
            flame_p,
            smoke_p,
            smoke,
            dousable: b.dousable,
        }
    }

    fn flags(&mut self, set: &ContentSet) -> FlagRules {
        const F: &str = "flags.ron";
        let f = &set.flags;
        let chain_blast = f
            .chain_blast
            .as_deref()
            .and_then(|b| self.blast(F, "chain_blast", b));
        FlagRules {
            burning_as: self
                .mat(F, "burning_as", &f.burning_as)
                .unwrap_or(MatId::AIR),
            charged_as: self
                .mat(F, "charged_as", &f.charged_as)
                .unwrap_or(MatId::AIR),
            charge_ticks: f.charge_ticks,
            chain_blast,
            graded_band: f.graded_band,
        }
    }

    // -- sfx.ron, blasts.ron ------------------------------------------------------------------

    fn sfx(&mut self, set: &ContentSet) -> Vec<String> {
        const F: &str = "sfx.ron";
        if set.sfx_classes.len() > TickStats::CLASSES {
            self.invalid(
                F,
                "sfx_classes",
                format!("at most {} classes", TickStats::CLASSES),
            );
        }
        for (i, name) in set.sfx_classes.iter().enumerate() {
            if name.is_empty() || self.sfx.insert(name.clone(), i as SfxClass).is_some() {
                self.invalid(F, name, "class names must be unique and non-empty");
            }
        }
        set.sfx_classes.clone()
    }

    fn blasts(&mut self, set: &ContentSet, mats: &[MatProps]) -> Vec<BlastProps> {
        const F: &str = "blasts.ron";
        if set.blasts.len() > 256 {
            self.invalid(F, "blasts", "at most 256 blasts");
        }
        let mut out = Vec::new();
        for (i, b) in set.blasts.iter().enumerate() {
            if self.blasts.insert(b.name.clone(), i as u8).is_some() {
                self.invalid(F, &b.name, "duplicate name");
            }
            let impulse = fx(b.impulse).unwrap_or_else(|| {
                self.invalid(F, &b.name, "impulse out of range");
                0
            });
            let debris = b.debris.as_ref().and_then(|d| self.mat(F, &b.name, d));
            if let Some(m) = debris
                && mats[usize::from(m.0)].tags.contains(MatTags::EXPLOSIVE)
            {
                self.invalid(F, &b.name, "debris material must not be Explosive");
            }
            if b.ignite_pct > 100 {
                self.invalid(F, &b.name, "ignite_pct must be 0..=100");
            }
            let halo_spawn = b.halo_spawn.as_ref().and_then(|(n, one_in)| {
                if *one_in == 0 {
                    self.invalid(F, &b.name, "halo_spawn one_in must be >= 1");
                }
                let m = self.mat(F, &b.name, n)?;
                if mats[usize::from(m.0)].tags.contains(MatTags::EXPLOSIVE) {
                    self.invalid(F, &b.name, "halo_spawn material must not be Explosive");
                }
                (*one_in >= 1).then_some((m, *one_in))
            });
            out.push(BlastProps {
                name: b.name.clone(),
                radius: b.radius,
                power: b.power,
                damage: b.damage,
                impulse,
                debris,
                ignite_pct: b.ignite_pct,
                halo_spawn,
                shatter: b.shatter,
            });
        }
        out
    }

    // -- element-families.ron -----------------------------------------------------------------

    fn reagent(&mut self, file: &str, item: &str, r: &Reagent, mats: &[MatProps]) -> Vec<MatId> {
        match r {
            Reagent::Mat(n) => self.mat(file, item, n).into_iter().collect(),
            Reagent::Tag(t) => {
                let bit = tag_bit(*t);
                let ids: Vec<MatId> = (0..mats.len())
                    .filter(|&i| mats[i].tags.contains(bit))
                    .map(|i| MatId(i as u8))
                    .collect();
                if ids.is_empty() {
                    self.invalid(file, item, format!("tag {t:?} matches no material"));
                }
                ids
            }
        }
    }

    fn reactions(&mut self, set: &ContentSet, mats: &[MatProps]) -> ReactionTable {
        match crate::elements::derive(set) {
            Ok(rows) => self.reaction_table(crate::elements::FILE, rows, mats),
            Err(e) => {
                self.errors.push(e);
                ReactionTable::empty(mats.len() as u8)
            }
        }
    }

    fn reaction_table(
        &mut self,
        file: &str,
        rows: Vec<(schema::Reaction, ReactionVerbs)>,
        mats: &[MatProps],
    ) -> ReactionTable {
        let n = mats.len() as u8; // <= MatId::LIMIT
        let mut table = ReactionTable::empty(n);
        let mut owner: Vec<Option<u16>> = vec![None; table.rules.len()];
        if rows.len() > usize::from(u16::MAX) {
            self.invalid(file, "reactions", "too many rules");
            return table;
        }
        for (i, (r, verbs)) in rows.into_iter().enumerate() {
            let item = format!("rule #{i} ({:?} + {:?})", r.a, r.b);
            let item = item.as_str();
            let p = prob(r.p).unwrap_or_else(|| {
                self.invalid(file, item, "p must be in 0.0..=1.0");
                0
            });
            let mut spawn = Vec::new();
            for (m, at, sp) in &r.spawn {
                let mat = self.product(file, item, m);
                let sp = prob(*sp);
                if sp.is_none() {
                    self.invalid(file, item, "spawn probability must be in 0.0..=1.0");
                }
                if let (Some(mat), Some(p)) = (mat, sp) {
                    spawn.push(SpawnRule {
                        product: mat,
                        at: *at,
                        p,
                    });
                }
            }
            let effect = r.effect.as_ref().map(|e| match e {
                Effect::Explode(b) => ReactionEffect::Explode {
                    blast: self.blast(file, item, b).unwrap_or(0),
                },
                Effect::FlashFill(b) => ReactionEffect::FlashFill {
                    blast: self.blast(file, item, b).unwrap_or(0),
                },
                Effect::Conduct => ReactionEffect::Conduct,
                Effect::Warp => ReactionEffect::Warp,
                Effect::Polymorph => ReactionEffect::Polymorph,
            });
            let sfx = r.sfx.as_ref().and_then(|s| {
                let c = self.sfx.get(&s.0).copied();
                if c.is_none() {
                    self.unknown(file, item, "sfx class", &s.0);
                }
                c
            });
            let rule = ReactionRule {
                verbs,
                p,
                a_becomes: r
                    .a_becomes
                    .as_ref()
                    .and_then(|m| self.product(file, item, m)),
                b_becomes: r
                    .b_becomes
                    .as_ref()
                    .and_then(|m| self.product(file, item, m)),
                a_flag: r.a_flag.map(flag_op),
                b_flag: r.b_flag.map(flag_op),
                a_aux: r.a_aux,
                b_aux: r.b_aux,
                spawn,
                effect,
                sfx,
            };
            let a_ids = self.reagent(file, item, &r.a, mats);
            let b_ids = self.reagent(file, item, &r.b, mats);
            for &a in &a_ids {
                for &b in &b_ids {
                    let k = usize::from(a.0) * usize::from(n) + usize::from(b.0);
                    if let Some(first) = owner[k] {
                        self.invalid(file, item, format!("also covered by rule #{first}"));
                    } else {
                        owner[k] = Some(i as u16);
                        table.rules[k] = Some(rule.clone());
                    }
                }
            }
        }
        table
    }

    // -- statuses.ron -------------------------------------------------------------------------

    fn statuses(&mut self, set: &ContentSet) -> Vec<StatusProps> {
        const F: &str = "statuses.ron";
        let mut out: Vec<StatusProps> = ALL_STATUS
            .iter()
            .map(|&kind| StatusProps {
                // Inert: a kind the content does not define never lasts.
                kind,
                threshold: 100,
                duration_turns: 0,
                modifiers: Vec::new(),
            })
            .collect();
        let mut seen = BTreeSet::new();
        for s in &set.statuses {
            let item = format!("{:?}", s.kind);
            if !seen.insert(s.kind) {
                self.invalid(F, &item, "duplicate status");
            }
            if s.threshold > 100 {
                self.invalid(F, &item, "threshold is a 0..=100 gauge");
            }
            if let Some(row) = out.iter_mut().find(|r| r.kind == s.kind) {
                *row = StatusProps {
                    kind: s.kind,
                    threshold: s.threshold,
                    duration_turns: s.duration_turns,
                    modifiers: s.modifiers.clone(),
                };
            }
        }
        out
    }

    // -- modules.ron, utilities.ron -----------------------------------------------------------

    fn modules(&mut self, set: &ContentSet, mats: &[MatProps]) -> Vec<ModuleProps> {
        const F: &str = "modules.ron";
        if set.modules.len() > 256 {
            self.invalid(F, "modules", "at most 256 modules");
        }
        let mut ids = BTreeSet::new();
        let mut out = Vec::new();
        for m in &set.modules {
            let item = m.id.as_str();
            if !ids.insert(m.id.as_str()) {
                self.invalid(F, item, "duplicate id");
            }
            let materials: Vec<MatId> = match &m.param {
                None => Vec::new(),
                Some(Param::Material(ns)) => {
                    ns.iter().filter_map(|n| self.mat(F, item, n)).collect()
                }
            };
            let s = m.stats.clone().unwrap_or_default();
            let blast = s.blast.as_ref().and_then(|b| self.blast(F, item, b));
            let speed = fx(s.speed).unwrap_or_else(|| {
                self.invalid(F, item, "speed out of range");
                0
            });
            let impulse = fx(s.impulse).unwrap_or_else(|| {
                self.invalid(F, item, "impulse out of range");
                0
            });
            let edge_spawn = s.edge_spawn.as_ref().and_then(|(n, one_in)| {
                if *one_in == 0 {
                    self.invalid(F, item, "edge_spawn one_in must be >= 1");
                }
                let mat_id = self.mat(F, item, n)?;
                if mats[usize::from(mat_id.0)]
                    .tags
                    .contains(MatTags::EXPLOSIVE)
                {
                    self.invalid(F, item, "edge_spawn material must not be Explosive");
                }
                (*one_in >= 1).then_some((mat_id, *one_in))
            });
            let mut mods = Vec::new();
            for md in &m.mods {
                mods.push(match *md {
                    StatMod::Copies(n) => sim::tables::StatMod::Copies(n),
                    StatMod::SpreadDeg(d) => {
                        if d > 360 {
                            self.invalid(F, item, "SpreadDeg must be <= 360");
                        }
                        let a = (u32::from(d.min(360)) * 65536 + 180) / 360;
                        sim::tables::StatMod::Spread(a.min(65535) as u16)
                    }
                    StatMod::DamagePct(p) => sim::tables::StatMod::DamagePct(p),
                    StatMod::ImpulsePct(p) => sim::tables::StatMod::ImpulsePct(p),
                    StatMod::GravityPct(p) => sim::tables::StatMod::GravityPct(p),
                    StatMod::CraterPct(p) => sim::tables::StatMod::CraterPct(p),
                    StatMod::Bounces(n) => sim::tables::StatMod::Bounces(n),
                    StatMod::CellsPct(p) => sim::tables::StatMod::CellsPct(p),
                });
            }
            let behaviours: Vec<_> = m
                .behaviours
                .iter()
                .map(|b| match *b {
                    Behaviour::Trail => sim::tables::Behaviour::Trail,
                    Behaviour::Cryo => sim::tables::Behaviour::Cryo,
                    Behaviour::Dig => sim::tables::Behaviour::Dig,
                    Behaviour::Homing { radius } => sim::tables::Behaviour::Homing { radius },
                    Behaviour::PhaseStep { distance } => {
                        sim::tables::Behaviour::PhaseStep { distance }
                    }
                    Behaviour::Boomerang => sim::tables::Behaviour::Boomerang,
                    Behaviour::ShedEcho => sim::tables::Behaviour::ShedEcho,
                    Behaviour::Vortex { radius, strength } => {
                        sim::tables::Behaviour::Vortex { radius, strength }
                    }
                    Behaviour::Burrow {
                        distance,
                        width,
                        power,
                    } => sim::tables::Behaviour::Burrow {
                        distance,
                        width,
                        power,
                    },
                    Behaviour::EmitGas {
                        species,
                        amount,
                        radius,
                    } => sim::tables::Behaviour::EmitGas {
                        species,
                        amount,
                        radius,
                    },
                    Behaviour::GasImpulse { radius, strength } => {
                        sim::tables::Behaviour::GasImpulse { radius, strength }
                    }
                })
                .collect();
            use sim::tables::DeliveryKind as D;
            // A gas brush channels its own species instead of painting a selected material.
            let needs_material = match m.kind {
                ModuleKind::Delivery(D::Brush) => {
                    item != "gas"
                        && !behaviours
                            .iter()
                            .any(|b| matches!(b, sim::tables::Behaviour::EmitGas { .. }))
                }
                ModuleKind::Delivery(D::Flask | D::Transmute | D::Construct(_) | D::Paint) => true,
                _ => false,
            } || behaviours.contains(&sim::tables::Behaviour::Trail)
                || matches!(item, "create_terrain" | "element" | "transmute");
            if needs_material && materials.is_empty() {
                self.invalid(
                    F,
                    item,
                    "Flask, material Brush, Transmute, Construct, Paint and Trail modules need a Material([...]) param",
                );
            }
            if !needs_material && m.param.is_some() {
                self.invalid(
                    F,
                    item,
                    "only Flask, material Brush, Transmute, Construct, Paint and Trail modules take a material",
                );
            }
            if !matches!(m.kind, ModuleKind::Delivery(_)) && m.stats.is_some() {
                self.invalid(F, item, "only deliveries have stats");
            }
            if matches!(m.kind, ModuleKind::Delivery(_)) && !mods.is_empty() {
                self.invalid(F, item, "deliveries take no mods (use a modifier)");
            }
            out.push(ModuleProps {
                id: m.id.clone(),
                kind: m.kind,
                pts: m.pts,
                stats: ModuleStats {
                    damage: s.damage,
                    speed,
                    gravity_pct: s.gravity_pct,
                    wind_pct: s.wind_pct,
                    blast,
                    bounces: s.bounces,
                    cells: s.cells,
                    range: s.range,
                    width: s.width,
                    power: s.power,
                    impulse,
                    edge_spawn,
                },
                mods,
                behaviours,
                materials,
                ultimate_only: m.ultimate_only,
            });
        }
        out
    }

    fn utilities(&mut self, set: &ContentSet) -> Vec<UtilityProps> {
        const F: &str = "utilities.ron";
        if set.utilities.len() > 256 {
            self.invalid(F, "utilities", "at most 256 utilities");
        }
        let mut ids = BTreeSet::new();
        let mut out = Vec::new();
        for u in &set.utilities {
            if !ids.insert(u.id.as_str()) {
                self.invalid(F, &u.id, "duplicate id");
            }
            if u.cooldown_turns == 0 {
                self.invalid(F, &u.id, "cooldown_turns must be at least 1");
            }
            let material = u.material.as_ref().and_then(|n| self.mat(F, &u.id, n));
            if (u.kind == UtilityKind::Bridge) != u.material.is_some() {
                self.invalid(
                    F,
                    &u.id,
                    "Bridge utilities paint one material; others take none",
                );
            }
            out.push(UtilityProps {
                id: u.id.clone(),
                kind: u.kind,
                cooldown_turns: u.cooldown_turns,
                range: u.range,
                material,
            });
        }
        out
    }

    // -- calamities.ron -----------------------------------------------------------------------

    fn calamities(&mut self, set: &ContentSet) -> Vec<CalamityProps> {
        const F: &str = "calamities.ron";
        let mut out: Vec<CalamityProps> = Vec::new();
        for c in &set.calamities {
            let props = match c {
                CalamityDef::AlchemicalStorm {
                    acid,
                    oil,
                    ember,
                    fire,
                    current,
                    meteor,
                    live_seconds,
                    crown_seconds,
                    rain_period,
                    bolt_radius,
                    bolt_damage,
                    meteor_power,
                    lethal_hits,
                } => {
                    let item = "AlchemicalStorm";
                    if live_seconds
                        .iter()
                        .chain(crown_seconds)
                        .any(|s| !(10..=180).contains(s))
                        || !(6..=60).contains(rain_period)
                        || !(1..=48).contains(bolt_radius)
                        || !(1..=500).contains(bolt_damage)
                        || !(100..=300).contains(meteor_power)
                        || !(1..=8).contains(lethal_hits)
                    {
                        self.invalid(F, item, "invalid storm timing or impact strength");
                        continue;
                    }
                    let [
                        Some(acid),
                        Some(oil),
                        Some(ember),
                        Some(fire),
                        Some(current),
                    ] = [acid, oil, ember, fire, current].map(|m| self.mat(F, item, m))
                    else {
                        continue;
                    };
                    if [acid, oil, ember, fire, current].contains(&MatId::AIR) {
                        self.invalid(F, item, "storm materials must not be Air");
                        continue;
                    }
                    self.blast(F, item, meteor).map(|meteor| {
                        CalamityProps::AlchemicalStorm(sim::tables::StormProps {
                            acid,
                            oil,
                            ember,
                            fire,
                            current,
                            meteor,
                            live_seconds: *live_seconds,
                            crown_seconds: *crown_seconds,
                            rain_period: *rain_period,
                            bolt_radius: *bolt_radius,
                            bolt_damage: *bolt_damage,
                            meteor_power: *meteor_power,
                            lethal_hits: *lethal_hits,
                        })
                    })
                }
                CalamityDef::LavaTide {
                    rise_px,
                    mat,
                    warning_rounds,
                    per_tick,
                } => self
                    .mat(F, "LavaTide", mat)
                    .map(|mat| CalamityProps::LavaTide {
                        rise_px: *rise_px,
                        mat,
                        warning_rounds: *warning_rounds,
                        per_tick: *per_tick,
                    }),
            };
            let Some(props) = props else { continue };
            if out.iter().any(|o| o.calamity() == props.calamity()) {
                self.invalid(F, format!("{:?}", props.calamity()), "duplicate calamity");
            }
            out.push(props);
        }
        out
    }
}
