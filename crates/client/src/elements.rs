//! Element colour derivation and projectile silhouette classification (Neon V1 spec).
//!
//! Pure presentation logic: inspects compiled [`sim::Tables`] and a seat's [`sim::Spellbook`] to
//! choose high-contrast occult-noir colours for spell tips, point lights, cast bursts, trails and
//! projectiles. Never feeds back into the sim.

use bevy::prelude::Color;
use sim::tables::{Behaviour, ConstructShape, DeliveryKind, ModuleKind, ModuleProps};
use sim::{ModuleRef, Spellbook, Tables};

use crate::palette::hex;

/// High-contrast occult-noir colour triad for an element (Neon V1 palette).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElementColors {
    /// Spell tip, point light, cast spark burst and trail particle tint.
    pub tip: [u8; 3],
    /// Projectile ring / liquid body / fuse tint.
    pub ring: [u8; 3],
    /// Projectile hot core / highlight tint.
    pub core: [u8; 3],
}

impl ElementColors {
    pub fn from_hex(tip: &str, ring: &str, core: &str) -> Self {
        Self {
            tip: hex(tip),
            ring: hex(ring),
            core: hex(core),
        }
    }

    pub fn tip_color(self) -> Color {
        Color::srgb_u8(self.tip[0], self.tip[1], self.tip[2])
    }
}

/// Tiny ink-rimmed projectile silhouette (Neon V1 spec).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProjectileShape {
    /// 5×5 diamond/orb (`spark_bolt`, `material_brush`, fallback).
    Bolt,
    /// 5×6 apothecary bottle with cork, glass neck and glowing liquid belly (`flask`).
    Flask,
    /// 6×6 round dark-iron shell with flickering 2 px top fuse spark (`lobbed_bomb`).
    Bomb,
    /// 6×6 dark-iron canister with element window and flickering fuse spark (`canister`).
    Canister,
    /// 7×7 spinning metallic 4-tooth star (`ricochet_saw`).
    Saw,
    /// 5×5 dark brass diamond with pulsing centre rune (`rune_mine`).
    Mine,
}

fn c_fire() -> ElementColors {
    ElementColors::from_hex("#FF8C24", "#FF771A", "#FFF07A")
}
fn c_electric() -> ElementColors {
    ElementColors::from_hex("#7DF2FF", "#2EA8FF", "#FFFFFF")
}
fn c_acid() -> ElementColors {
    ElementColors::from_hex("#80FF33", "#6CE026", "#C7FF66")
}
fn c_oil() -> ElementColors {
    // Iridescent petrol-violet so it pops against the occult-noir backdrop.
    ElementColors::from_hex("#A66BFF", "#7B3FE4", "#E3C2FF")
}
fn c_water() -> ElementColors {
    ElementColors::from_hex("#3F93E0", "#285D8A", "#CFEFFA")
}
fn c_ice() -> ElementColors {
    ElementColors::from_hex("#6EDCFA", "#6ED4F5", "#F2F7FC")
}
fn c_lava() -> ElementColors {
    ElementColors::from_hex("#FF4D23", "#B01D04", "#FFCE4A")
}
fn c_snow() -> ElementColors {
    ElementColors::from_hex("#E4E8FF", "#B4BCE0", "#FFFFFF")
}
/// Loose powder: brass light, so a beam or muzzle ring shows on dark stone, over
/// a grey body. The hotter [`c_gunpowder`] belongs to lit shells and bombs.
fn c_powder() -> ElementColors {
    ElementColors::from_hex("#D9A25A", "#8E8482", "#FFD08A")
}
fn c_brimstone() -> ElementColors {
    ElementColors::from_hex("#F5DF4D", "#E8D438", "#FFFAD1")
}
fn c_gunpowder() -> ElementColors {
    ElementColors::from_hex("#F0A53A", "#C96A1B", "#FFF07A")
}
fn c_slime() -> ElementColors {
    ElementColors::from_hex("#7BE048", "#649E3C", "#D49BFF")
}
fn c_arcane() -> ElementColors {
    ElementColors::from_hex("#46E0D8", "#46E0D8", "#F0B8FF")
}
fn c_hexooze() -> ElementColors {
    ElementColors::from_hex("#F542B3", "#C93898", "#FFC2EA")
}
fn c_toxic() -> ElementColors {
    ElementColors::from_hex("#5EDB4F", "#43943E", "#C2FFA8")
}
fn c_crystal() -> ElementColors {
    ElementColors::from_hex("#D99BFF", "#BA8CE0", "#FFFFFF")
}
fn c_earth_brass() -> ElementColors {
    ElementColors::from_hex("#E4C07A", "#B89352", "#FFF3D1")
}
fn c_generic_bolt() -> ElementColors {
    ElementColors::from_hex("#E4C07A", "#B89352", "#FFF8DC")
}
fn c_saw() -> ElementColors {
    ElementColors::from_hex("#E4C07A", "#9CA3B8", "#FFFFFF")
}
fn c_shroom() -> ElementColors {
    ElementColors::from_hex("#4AE3C6", "#369188", "#D658A4")
}

/// Gas accents follow the vapor rather than the color of the source liquid.
/// Neutral mist and flame have independent channels in the fluid field.
pub fn gas_colors(species: Option<sim::GasSpecies>, burning: bool) -> ElementColors {
    use sim::GasSpecies::{Brine, Ether, Miasma, Steam};
    if burning {
        return c_fire();
    }
    match species {
        None => ElementColors::from_hex("#F3F6FF", "#CBDBEE", "#FFFFFF"),
        Some(Miasma) => c_oil(),
        Some(Brine) => ElementColors::from_hex("#89FF30", "#52CD1B", "#DBFF9C"),
        Some(Ether) => c_arcane(),
        Some(Steam) => ElementColors::from_hex("#CFE6F5", "#7FA9C7", "#FFFFFF"),
    }
}

pub fn gas_tip(tip: sim::view::BodyAdornments, tables: &Tables) -> Option<ElementColors> {
    (tip.emitter == sim::view::EmitterHead::Gas).then(|| {
        if (!tip.neutral_gas || tip.cryo)
            && let Some(m) = tip.material.and_then(|id| tables.mat(id))
        {
            return gas_element(&m.name);
        }
        gas_colors(
            if tip.neutral_gas { None } else { tip.gas },
            tip.burning_gas,
        )
    })
}

fn gas_element(name: &str) -> ElementColors {
    use sim::GasSpecies::{Brine, Ether, Miasma, Steam};
    let species = match name {
        "Acid" => Some(Brine),
        // Deeper and bluer than the slime itself, so its fog is never taken for Acid.
        "Slime" => return ElementColors::from_hex("#2FB874", "#1E7A50", "#D49BFF"),
        "HexOoze" => return c_hexooze(),
        "Electricity" => return c_electric(),
        "Ice" => return c_ice(),
        "Snow" => return ElementColors::from_hex("#D5CBFF", "#9E96D3", "#FFFFFF"),
        "Gunpowder" => return ElementColors::from_hex("#CA8B73", "#925245", "#FFDA84"),
        "Brimstone" => return c_brimstone(),
        "Lava" => return c_lava(),
        "Water" => Some(Steam),
        "ArcaneFlux" => Some(Ether),
        "Oil" => Some(Miasma),
        _ => None,
    };
    gas_colors(species, matches!(name, "Fire" | "Lava"))
}

/// Element colours for a material by name (Neon V1 palette).
pub fn material_colors(name: &str) -> ElementColors {
    match name {
        "Fire" | "Ember" => c_fire(),
        "Lava" => c_lava(),
        "Electricity" => c_electric(),
        "Acid" => c_acid(),
        "Oil" | "OilVapor" => c_oil(),
        "Water" | "Steam" => c_water(),
        "Ice" => c_ice(),
        "Snow" => c_snow(),
        "Brimstone" => c_brimstone(),
        "Gunpowder" => c_powder(),
        "Slime" => c_slime(),
        "ArcaneFlux" => c_arcane(),
        "HexOoze" => c_hexooze(),
        "ToxicGas" => c_toxic(),
        "Crystal" => c_crystal(),
        "BouncyShroom" => c_shroom(),
        "Wood" | "Stone" | "Dirt" | "Sand" | "Metal" | "Bedrock" | "Ash" | "Smoke" => {
            c_earth_brass()
        }
        _ => c_arcane(),
    }
}

/// Fallback element colours for a delivery module without an explicit material/element.
pub fn module_fallback_colors(m: &ModuleProps) -> ElementColors {
    if let Some(species) = m.behaviours.iter().find_map(|behavior| match behavior {
        Behaviour::EmitGas { species, .. } => Some(*species),
        _ => None,
    }) {
        return gas_colors(Some(species), false);
    }
    match m.kind {
        ModuleKind::Delivery(DeliveryKind::Arc) => c_electric(),
        ModuleKind::Delivery(DeliveryKind::Lob) => c_gunpowder(),
        ModuleKind::Delivery(DeliveryKind::Saw) => c_saw(),
        ModuleKind::Delivery(DeliveryKind::Drill | DeliveryKind::Fault) => c_earth_brass(),
        ModuleKind::Delivery(DeliveryKind::Construct(_)) => c_earth_brass(),
        ModuleKind::Delivery(DeliveryKind::Transmute | DeliveryKind::Paint) => c_arcane(),
        ModuleKind::Delivery(DeliveryKind::Bolt | DeliveryKind::Mine) => c_generic_bolt(),
        ModuleKind::Delivery(DeliveryKind::Flask | DeliveryKind::Brush) => c_arcane(),
        _ => c_generic_bolt(),
    }
}

/// Projectile silhouette for a delivery module index.
pub fn shape_for_module(tables: &Tables, module: u8) -> ProjectileShape {
    let Some(m) = tables.modules.get(usize::from(module)) else {
        return ProjectileShape::Bolt;
    };
    match m.kind {
        ModuleKind::Delivery(DeliveryKind::Flask | DeliveryKind::Transmute) => {
            ProjectileShape::Flask
        }
        ModuleKind::Delivery(DeliveryKind::Lob) => {
            if m.id == "ball" {
                // Ball effects and the shell itself are drawn in spell_fx.
                ProjectileShape::Bolt
            } else if m.id == "canister" {
                ProjectileShape::Canister
            } else {
                ProjectileShape::Bomb
            }
        }
        ModuleKind::Delivery(DeliveryKind::Construct(
            ConstructShape::Boulder | ConstructShape::Dome,
        )) => ProjectileShape::Bomb,
        ModuleKind::Delivery(DeliveryKind::Saw) => ProjectileShape::Saw,
        ModuleKind::Delivery(DeliveryKind::Mine) => ProjectileShape::Mine,
        _ => ProjectileShape::Bolt,
    }
}

/// Each delivery owns its preceding modifiers, even in mixed volleys. Exclude
/// trailing idle modifiers so they cannot recolour a projectile that already fired.
fn stages<'a>(tables: &Tables, slots: &'a [ModuleRef]) -> Vec<&'a [ModuleRef]> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, r) in slots.iter().enumerate() {
        if tables
            .modules
            .get(usize::from(r.module))
            .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
        {
            out.push(&slots[start..=i]);
            start = i + 1;
        }
    }
    out
}

/// Only inherit from the next delivery if the current one carries it.
fn payloads<'a>(
    tables: &'a Tables,
    stages: &'a [&'a [ModuleRef]],
) -> impl Iterator<Item = &'a [ModuleRef]> {
    stages.iter().skip(1).copied().take_while(|stage| {
        stage.iter().any(|r| {
            tables
                .modules
                .get(usize::from(r.module))
                .is_some_and(|m| matches!(m.kind, ModuleKind::Trigger(_)))
        })
    })
}

/// Finds the delivery slot in a stage, if any.
fn stage_delivery<'a>(tables: &'a Tables, stage: &[ModuleRef]) -> Option<(u8, &'a ModuleProps)> {
    stage.iter().find_map(|r| {
        let m = tables.modules.get(usize::from(r.module))?;
        matches!(m.kind, ModuleKind::Delivery(_)).then_some((r.module, m))
    })
}

/// Priority 1 & 2: explicit element on a stage (bound material on delivery/modifier, or explicit
/// elemental delivery/modifier like `lightning_arc`, `cryo`, `lobbed_bomb`). Returns `None` for
/// inert/generic roots (`canister`, plain `spark_bolt`, etc.) so callers can inherit child stages.
fn stage_explicit_colors(tables: &Tables, stage: &[ModuleRef]) -> Option<ElementColors> {
    // Priority 1: bound material on Delivery first, then Modifier (e.g. material_trail).
    for want_delivery in [true, false] {
        for r in stage {
            let Some(m) = tables.modules.get(usize::from(r.module)) else {
                continue;
            };
            let is_delivery = matches!(m.kind, ModuleKind::Delivery(_));
            if is_delivery != want_delivery {
                continue;
            }
            if let Some(mat) = r.material
                && let Some(props) = tables.materials.get(usize::from(mat.0))
            {
                return Some(material_colors(&props.name));
            }
        }
    }
    // Priority 2: explicit elemental Delivery or Modifier.
    for r in stage {
        let Some(m) = tables.modules.get(usize::from(r.module)) else {
            continue;
        };
        if matches!(m.kind, ModuleKind::Delivery(DeliveryKind::Arc)) {
            return Some(c_electric());
        }
        if m.behaviours.contains(&Behaviour::Cryo) {
            return Some(c_ice());
        }
        if matches!(m.kind, ModuleKind::Delivery(DeliveryKind::Lob))
            && (m.id == "lobbed_bomb" || m.stats.blast.is_some())
        {
            return Some(c_gunpowder());
        }
    }
    None
}

/// Resolves the element colours of one stage, falling back to its delivery's generic colour.
fn resolve_stage(tables: &Tables, stage: &[ModuleRef]) -> ElementColors {
    if let Some(c) = stage_explicit_colors(tables, stage) {
        return c;
    }
    if let Some((_, m)) = stage_delivery(tables, stage) {
        return module_fallback_colors(m);
    }
    c_generic_bolt()
}

/// New emitters own suffix modifiers. Consult the same target map as the
/// compiler so a following element never leaks into the next projectile.
fn emitter_colors(
    t: &Tables,
    rail: &[ModuleRef],
    module: Option<u8>,
    occurrence: usize,
) -> Option<ElementColors> {
    if !sim::uses_emitters(t, rail) {
        return None;
    }
    let mut candidates = rail.iter().enumerate().filter(|(_, r)| {
        module.is_none_or(|id| id == r.module)
            && t.modules
                .get(usize::from(r.module))
                .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
    });
    let (index, carrier) = candidates
        .clone()
        .nth(occurrence)
        .or_else(|| candidates.next_back())?;
    let delivery = t.modules.get(usize::from(carrier.module))?;
    let mut bound = carrier.material;
    let mut vapor = None;
    let mut accent = None;
    let active = sim::rune_activity(t, rail);
    for ((r, owner), enabled) in rail.iter().zip(sim::rune_targets(t, rail)).zip(active) {
        if !enabled || owner.map(usize::from) != Some(index) {
            continue;
        }
        let m = t.modules.get(usize::from(r.module))?;
        if m.id == "element" && delivery.id == "gas" {
            vapor = r
                .material
                .and_then(|id| t.mat(id))
                .map(|m| gas_element(&m.name));
        }
        match m.id.as_str() {
            "element" | "create_terrain" | "transmute" | "material_trail" => bound = r.material,
            "trail" => accent = Some(c_fire()),
            "lightning" => accent = Some(c_electric()),
            "cryo" => accent = Some(c_ice()),
            _ if delivery.id == "gas" && vapor.is_none() => {
                // Stored legacy species remain playable after the palette change.
                if let Some(species) = m.behaviours.iter().find_map(|behavior| match behavior {
                    Behaviour::EmitGas { species, .. } => Some(*species),
                    _ => None,
                }) {
                    vapor = Some(gas_colors(Some(species), false));
                }
            }
            _ => {}
        }
    }
    if delivery.id == "gas" {
        return Some(vapor.unwrap_or_else(|| gas_colors(None, false)));
    }
    bound
        .and_then(|m| t.mat(m))
        .map(|m| material_colors(&m.name))
        .or(accent)
        .or_else(|| Some(module_fallback_colors(delivery)))
}

/// Resolves the spell's element colours following Neon's priority order:
/// 1. Bound material on root Delivery or Modifier.
/// 2. Explicit elemental Delivery/Modifier (`lightning_arc`, `cryo`, `lobbed_bomb`).
/// 3. Inert/generic root (`canister`, plain `spark_bolt`) followed by a Trigger → first child stage.
/// 4. Root delivery's generic fallback colour.
pub fn spell_element(tables: &Tables, book: &Spellbook, slot: u8) -> ElementColors {
    let Some((spell, _)) = book.slot(slot) else {
        return c_generic_bolt();
    };
    let slots = &spell.0;
    if let Some(colors) = emitter_colors(tables, slots, None, 0) {
        return colors;
    }
    let st = stages(tables, slots);
    let Some(root) = st.first() else {
        return c_generic_bolt();
    };
    if let Some(c) = stage_explicit_colors(tables, root) {
        return c;
    }
    // Priority 3: inherit first child stage's element (explicit first, then fallback).
    for child in payloads(tables, &st) {
        if let Some(c) = stage_explicit_colors(tables, child) {
            return c;
        }
    }
    if let Some(child) = payloads(tables, &st).next() {
        return resolve_stage(tables, child);
    }
    resolve_stage(tables, root)
}

/// Resolves the element colours for a spawned projectile body of `module` from `book.slot(slot)`.
/// `occurrence` distinguishes repeated deliveries of the same module across trigger stages (e.g.
/// *Volatile Gel* `[flask(Slime), on_impact, flask(ArcaneFlux)]`).
pub fn body_element(
    tables: &Tables,
    book: &Spellbook,
    slot: u8,
    module: u8,
    occurrence: usize,
) -> ElementColors {
    let slots = book.slot(slot).map_or(&[][..], |(s, _)| &s.0[..]);
    if let Some(colors) = emitter_colors(tables, slots, Some(module), occurrence) {
        return colors;
    }
    let st = stages(tables, slots);
    let matching: Vec<(usize, &[ModuleRef])> = st
        .iter()
        .enumerate()
        .filter(|(_, s)| stage_delivery(tables, s).is_some_and(|(id, _)| id == module))
        .map(|(i, s)| (i, *s))
        .collect();
    if let Some(&(stage_idx, stage)) = matching.get(occurrence).or_else(|| matching.last()) {
        if stage_idx == 0 {
            // Root projectile uses the spell-level inheritance for inert carriers like `canister`
            // or plain `spark_bolt` carrying a child trigger payload.
            if let Some(c) = stage_explicit_colors(tables, stage) {
                return c;
            }
            for child in payloads(tables, &st) {
                if let Some(c) = stage_explicit_colors(tables, child) {
                    return c;
                }
            }
            return resolve_stage(tables, stage);
        }
        return resolve_stage(tables, stage);
    }
    if let Some(m) = tables.modules.get(usize::from(module)) {
        return module_fallback_colors(m);
    }
    spell_element(tables, book, slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped() -> (Tables, Vec<Spellbook>) {
        let files = content::builtin::files();
        let set = content::load(&files).expect("load");
        let tables = content::compile(&set).expect("compile");
        let books = content::spellbooks(&set, &tables).expect("spellbooks");
        (tables, books)
    }

    fn mod_id(tables: &Tables, id: &str) -> u8 {
        tables.modules.iter().position(|m| m.id == id).expect(id) as u8
    }

    #[test]
    fn shipped_spellbooks_resolve_to_expected_elements() {
        let (t, books) = shipped();
        let by_name = |name: &str| books.iter().find(|b| b.name == name).expect(name);

        // Ignis (TF-Sim-v15 Terrain-Churn 5+2 starter book)
        let ignis = by_name("Ignis");
        assert_eq!(spell_element(&t, ignis, 0), c_fire(), "Ember Dart");
        assert_eq!(spell_element(&t, ignis, 1), c_earth_brass(), "Slag Bastion");
        assert_eq!(
            spell_element(&t, ignis, 2),
            c_brimstone(),
            "Brimstone Boulder"
        );
        assert_eq!(spell_element(&t, ignis, 3), c_earth_brass(), "Magma Lance");
        assert_eq!(
            spell_element(&t, ignis, 4),
            c_gunpowder(),
            "Brimstone Mortar"
        );
        assert_eq!(
            body_element(&t, ignis, 4, mod_id(&t, "lobbed_bomb"), 0),
            c_gunpowder()
        );
        assert_eq!(body_element(&t, ignis, 4, mod_id(&t, "flask"), 0), c_oil());
        assert_eq!(spell_element(&t, ignis, 6), c_powder(), "Volcanic Monolith");

        // Vial (TF-Sim-Polish Terrain-Churn 5+2 starter book)
        let vial = by_name("Vial");
        assert_eq!(spell_element(&t, vial, 0), c_shroom(), "Spore Dome");
        assert_eq!(spell_element(&t, vial, 1), c_acid(), "Acid Geyser");
        assert_eq!(spell_element(&t, vial, 2), c_shroom(), "Shroom Trampoline");
        assert_eq!(spell_element(&t, vial, 3), c_acid(), "Mole Acid");
        assert_eq!(spell_element(&t, vial, 4), c_slime(), "Volatile Gel");

        // Volatile Gel (slot 4): stage 0 is Slime, triggered stage 1 is ArcaneFlux.
        let flask = mod_id(&t, "flask");
        assert_eq!(body_element(&t, vial, 3, flask, 0), c_acid());
        assert_eq!(body_element(&t, vial, 4, flask, 0), c_slime());
        assert_eq!(body_element(&t, vial, 4, flask, 1), c_arcane());

        // Volta (TF-Sim-v15 Terrain-Churn 5+2 starter book)
        let volta = by_name("Volta");
        assert_eq!(spell_element(&t, volta, 0), c_crystal(), "Cryo Bridge");
        assert_eq!(spell_element(&t, volta, 1), c_ice(), "Storm Pillar");
        assert_eq!(spell_element(&t, volta, 2), c_saw(), "Gale Saw");
        assert_eq!(spell_element(&t, volta, 3), c_electric(), "Thunder Cleaver");
        assert_eq!(spell_element(&t, volta, 4), c_water(), "Thunderhead");

        // Geoclast (TF-Sim-v15 4th starter book)
        let geoclast = by_name("Geoclast");
        assert_eq!(
            spell_element(&t, geoclast, 0),
            c_earth_brass(),
            "Runic Painter"
        );
        assert_eq!(
            spell_element(&t, geoclast, 1),
            c_earth_brass(),
            "Bastion Dome"
        );
        assert_eq!(
            spell_element(&t, geoclast, 2),
            c_earth_brass(),
            "Avalanche Drop"
        );
        assert_eq!(
            spell_element(&t, geoclast, 3),
            c_gunpowder(),
            "Mole Shatter"
        );
        assert_eq!(
            spell_element(&t, geoclast, 4),
            c_earth_brass(),
            "Forge Lance"
        );
        assert_eq!(
            spell_element(&t, geoclast, 5),
            c_earth_brass(),
            "Worldforge Citadel"
        );
        assert_eq!(
            spell_element(&t, geoclast, 6),
            c_gunpowder(),
            "Tectonic Obliteration"
        );
    }

    #[test]
    fn mixed_shots_keep_their_own_colours_and_ignore_idle_modifiers() {
        let (t, _) = shipped();
        let mut book = t.default_spellbook.clone();
        let rune = |id| ModuleRef {
            module: mod_id(&t, id),
            material: None,
        };
        let bolt = rune("spark_bolt");
        let bomb = rune("lobbed_bomb");
        book.spells[0].0 = vec![bolt];
        let plain = spell_element(&t, &book, 0);
        book.spells[0].0 = vec![bolt, rune("cryo")];
        assert_eq!(spell_element(&t, &book, 0), plain);
        book.spells[0].0 = vec![bolt, bomb];
        assert_eq!(body_element(&t, &book, 0, bolt.module, 0), plain);
        assert_eq!(body_element(&t, &book, 0, bomb.module, 0), c_gunpowder());
        book.spells[0].0 = vec![bolt, rune("on_impact"), bomb];
        assert_eq!(body_element(&t, &book, 0, bolt.module, 0), c_gunpowder());
    }

    #[test]
    fn composable_emitter_colours_follow_their_own_suffixes() {
        let (t, _) = shipped();
        let mut book = t.default_spellbook.clone();
        let acid = sim::MatId(t.materials.iter().position(|m| m.name == "Acid").unwrap() as u8);
        let part = |id, material| ModuleRef {
            module: mod_id(&t, id),
            material,
        };
        book.spells[0].0 = vec![
            part("ball", None),
            part("element", Some(acid)),
            part("on_impact", None),
            part("ball", None),
            part("lightning", None),
        ];
        let ball = mod_id(&t, "ball");
        assert_eq!(spell_element(&t, &book, 0), c_acid());
        assert_eq!(body_element(&t, &book, 0, ball, 0), c_acid());
        assert_eq!(body_element(&t, &book, 0, ball, 1), c_electric());
    }

    #[test]
    fn projectile_shapes_match_delivery_modules() {
        let (t, _) = shipped();
        assert_eq!(
            shape_for_module(&t, mod_id(&t, "spark_bolt")),
            ProjectileShape::Bolt
        );
        assert_eq!(
            shape_for_module(&t, mod_id(&t, "flask")),
            ProjectileShape::Flask
        );
        assert_eq!(
            shape_for_module(&t, mod_id(&t, "lobbed_bomb")),
            ProjectileShape::Bomb
        );
        assert_eq!(
            shape_for_module(&t, mod_id(&t, "canister")),
            ProjectileShape::Canister
        );
        assert_eq!(
            shape_for_module(&t, mod_id(&t, "ricochet_saw")),
            ProjectileShape::Saw
        );
        assert_eq!(
            shape_for_module(&t, mod_id(&t, "rune_mine")),
            ProjectileShape::Mine
        );
    }
}
