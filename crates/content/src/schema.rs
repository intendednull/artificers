//! The RON authoring form of `content/*.ron` (tech §3.1–§3.4, §3.6).
//!
//! Names refer to other rows by [`Name`] (a bare RON identifier such as `Acid`, or a string).
//! Closed sets that are code (phases, status kinds, delivery and trigger kinds, damage kinds,
//! calamities) are the sim's own enums, so the data cannot name a verb the sim lacks (D10).
//! Optional fields default to empty/`None`; read every file with [`crate::ron_options`].

use serde::{Deserialize, Deserializer, Serialize};
use sim::tables::{ModuleKind, StatusKind, StatusMod};
use sim::{Calamity, DamageKind, Phase, WindPreset};

/// A reference to a material (or other closed-by-data name) written as a bare RON identifier:
/// `Mat(Acid)`, `b_becomes: Air`, `edge: Soft`.
///
/// RON cannot accept both forms in one field (`deserialize_any` turns a bare identifier into a
/// unit value), so blast names stay strings as the spec writes them (`blast: "bomb"`). Formats
/// without identifiers (JSON) accept a string here.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Name(pub String);

impl<'de> Deserialize<'de> for Name {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = Name;
            fn expecting(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
                f.write_str("a name (identifier or string)")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Name, E> {
                Ok(Name(v.to_owned()))
            }
        }
        d.deserialize_identifier(V)
    }
}

/// Every authored table that reaches the sim, as loaded from `content/` by [`crate::load`].
/// Input to [`crate::compile`]. One field per file (`spellbooks` is the `spellbooks/` folder).
///
/// Presentation (`render.ron`, `theme.ron`, `audio.ron`) is [`crate::present::Presentation`]
/// and never reaches the sim or `content_hash`; the per-material `render` blocks live here only
/// because they are authored beside the material.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ContentSet {
    pub materials: Vec<Material>,
    /// Form ladders and responses. Expansion uses the current materials at compile time.
    pub elements: crate::elements::Families,
    pub vapors: Vec<crate::elements::Vapor>,
    pub statuses: Vec<Status>,
    pub modules: Vec<Module>,
    pub utilities: Vec<Utility>,
    pub blasts: Vec<Blast>,
    pub calamities: Vec<CalamityDef>,
    /// What the `BURNING` / `CHARGED` flags stand in for (`flags.ron`, tech §2.3).
    pub flags: FlagsDef,
    /// Audio classes (`sfx.ron`): index = `sim::SfxClass`, at most `TickStats::CLASSES`.
    /// Reactions name them in `sfx:`; the audio director maps them to patches.
    pub sfx_classes: Vec<String>,
    /// Pre-built spellbooks (`spellbooks/*.ron`), in file-name order.
    pub spellbooks: Vec<SpellbookDef>,
}

// ---------------------------------------------------------------------------------------------
// §3.1 Materials

/// One material (tech §3.1). `id` is the stable material id (CD §2.1: 0 = Air … 27).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Material")]
pub struct Material {
    pub id: u8,
    pub name: String,
    /// One ASCII character, shared by test fixtures and the LLM map.
    pub glyph: String,
    pub phase: Phase,
    #[serde(default)]
    pub density: u8,
    #[serde(default)]
    pub flow: u8,
    #[serde(default)]
    pub wind: u8,
    /// Blast resistance; 255 = indestructible.
    #[serde(default)]
    pub hardness: u8,
    #[serde(default)]
    pub tags: Vec<Tag>,
    #[serde(default)]
    pub aux: Aux,
    /// How a `BURNING` cell of this material burns; `None` = cannot burn. A material with a
    /// burn block must have `aux: None` and must not be `Conductive` (tech §2.3).
    #[serde(default)]
    pub burn: Option<BurnDef>,
    /// Solids only.
    #[serde(default)]
    pub surface: Option<Surface>,
    #[serde(default)]
    pub stain: Option<Stain>,
    #[serde(default)]
    pub contact_damage: Option<ContactDamage>,
    #[serde(default)]
    pub rubble: Option<Name>,
    #[serde(default)]
    pub collapses: bool,
    /// Extra `Fill` keep-out margin in px around rival-team Artificers (terrain-flux-spec §3.3).
    #[serde(default)]
    pub keep_out: u8,
    pub render: Render,
    pub obs: Obs,
}

/// Material tags. Compiled to `sim::tables::MatTags`; reaction rules over tags are expanded into
/// the dense pair table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tag {
    Flammable,
    Igniter,
    Conductive,
    Corrosive,
    Corrodible,
    Hazard,
    Meltable,
    Explosive,
    Slippery,
    Bouncy,
    Anchor,
    Soft,
    /// Spells that place this material wait at least [`sim::LAVA_FLOOR_TICKS`].
    LongWait,
}

/// `aux` role: `None | Lifetime(min, max, on_expire) | Decay(p, on_expire) | Budget(n)`
/// (tech §3.1). `Decay`'s `p` is a per-tick probability, `0.0..=1.0`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Aux {
    #[default]
    None,
    Lifetime(u8, u8, Name),
    Decay(f64, Name),
    Budget(u8),
}

/// `burn: Some((ticks: (90, 180), becomes: Ember, flame: 0.08, smoke: (Smoke, 0.05)))`.
/// `flame` and the smoke chance are per-tick probabilities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BurnDef {
    pub ticks: (u8, u8),
    pub becomes: Name,
    pub flame: f64,
    #[serde(default)]
    pub smoke: Option<(Name, f64)>,
    /// Whether water (any rule matched through the `BURNING` stand-in) can put it out.
    /// Default `true`; Oil is `false` (burns down to the waterline).
    #[serde(default = "yes")]
    pub dousable: bool,
}

fn yes() -> bool {
    true
}

/// `flags.ron`: `(burning_as: Fire, charged_as: Electricity, charge_ticks: 20, chain_blast: "gunpowder_cell")`.
/// `Air` = no stand-in; `chain_blast` defaults to `None`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagsDef {
    pub burning_as: Name,
    pub charged_as: Name,
    pub charge_ticks: u8,
    #[serde(default)]
    pub chain_blast: Option<String>,
    /// Graded carving shortfall band (terrain-flux-spec §3.2; default 40).
    #[serde(default = "default_graded_band")]
    pub graded_band: u8,
}

fn default_graded_band() -> u8 {
    40
}

impl Default for FlagsDef {
    fn default() -> FlagsDef {
        FlagsDef {
            burning_as: Name("Air".into()),
            charged_as: Name("Air".into()),
            charge_ticks: 0,
            chain_blast: None,
            graded_band: 40,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surface {
    pub friction: u8,
    pub bounce: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stain {
    pub kind: StatusKind,
    /// Gauge points per contact tick.
    pub rate: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactDamage {
    pub hp_per_second: u16,
    pub kind: DamageKind,
    /// Per-turn cap (P3b, Neon's F6/N4 ruling): `Some(n)` limits the damage a artificer takes
    /// from touching *capped* materials to `n` HP per turn (after status scaling). All capped
    /// materials share one per-artificer counter that resets at every turn start; each caps it at
    /// its own `n`. `None`: only `sim::LINGER_LIMIT` applies (Lava, Acid, Electricity).
    #[serde(default)]
    pub turn_cap: Option<u16>,
}

/// Presentation of a material (tech §11.1). Never reaches the sim or `content_hash`.
///
/// `edge` and `anim` are free names until Neon and track C fix their closed sets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Render {
    /// `#RRGGBB` tones, dark → highlight (UA §1.2 B), selected by the cell's `shade`.
    pub palette: Vec<String>,
    /// Opacity in percent (100 = opaque; water 78, smoke 55 …).
    #[serde(default = "full_alpha")]
    pub alpha: u8,
    /// Emissive glow colour `#RRGGBB`, if the material glows.
    #[serde(default)]
    pub glow: Option<String>,
    /// Emissive strength in percent (0 = none).
    #[serde(default)]
    pub emissive: u8,
    #[serde(default)]
    pub edge: Option<Name>,
    #[serde(default)]
    pub anim: Option<Name>,
    /// Micro-pattern distributing the tones over the body (`Coarse`, `Planks`, `Panels`,
    /// `Ripple`, `Clumps`); `None` = per-cell 1×1 grain from `shade`. A free name like
    /// `edge` and `anim`.
    #[serde(default)]
    pub pattern: Option<Name>,
}

fn full_alpha() -> u8 {
    100
}

/// LLM observation hints (tech §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Obs {
    pub priority: u8,
    #[serde(default)]
    pub hazard: Option<DamageKind>,
}

// ---------------------------------------------------------------------------------------------
// §3.2 Reactions

/// One expanded contact outcome (tech §3.2). Also reads the migration oracle.
/// Unset outcomes leave that side unchanged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Reaction")]
pub struct Reaction {
    pub a: Reagent,
    pub b: Reagent,
    /// Probability per sample, `0.0..=1.0`.
    pub p: f64,
    #[serde(default)]
    pub a_becomes: Option<Name>,
    #[serde(default)]
    pub b_becomes: Option<Name>,
    #[serde(default)]
    pub a_flag: Option<FlagOp>,
    #[serde(default)]
    pub b_flag: Option<FlagOp>,
    #[serde(default)]
    pub a_aux: i8,
    #[serde(default)]
    pub b_aux: i8,
    /// `(material, where, probability)`.
    #[serde(default)]
    pub spawn: Vec<(Name, sim::tables::SpawnAt, f64)>,
    #[serde(default)]
    pub effect: Option<Effect>,
    /// Audio class name counted in `TickStats` (UA §2.1).
    #[serde(default)]
    pub sfx: Option<Name>,
}

/// A reagent: one material or every material with a tag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reagent {
    Mat(Name),
    Tag(Tag),
}

/// `Set(BURNING)` / `Clear(CHARGED)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlagOp {
    Set(CellFlag),
    Clear(CellFlag),
}

/// Cell flags that data may set or clear (`MOVED` and `DECAL` are code-only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellFlag {
    #[serde(rename = "BURNING")]
    Burning,
    #[serde(rename = "CHARGED")]
    Charged,
}

/// Non-local outcome, by named parameter block in `blasts` (tech §3.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    /// Blast name, e.g. `Explode("gunpowder_cell")`.
    Explode(String),
    Conduct,
    FlashFill(String),
    Warp,
    Polymorph,
}

/// A named blast parameter block (`blasts.ron`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Blast")]
pub struct Blast {
    pub name: String,
    pub radius: u16,
    pub power: u8,
    pub damage: u16,
    /// Impulse in px/tick; converted to `Fx`.
    pub impulse: f64,
    #[serde(default)]
    pub debris: Option<Name>,
    /// Percentage (0..=100) chance to set `BURNING` on burnable cells in the halo.
    #[serde(default)]
    pub ignite_pct: u8,
    /// Optional `(material, one_in)` spawned in `1 / one_in` air cells in the halo.
    #[serde(default)]
    pub halo_spawn: Option<(Name, u8)>,
    /// Shatter blast mode (expands 8 px/tick, turns solids with `rubble` into 30% Air + 70% rubble).
    #[serde(default)]
    pub shatter: bool,
}

// ---------------------------------------------------------------------------------------------
// §3.3 Statuses

/// One status (tech §3.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Status")]
pub struct Status {
    pub kind: StatusKind,
    /// Stain gauge (0..=100) at which the status takes hold.
    pub threshold: u8,
    pub duration_turns: u8,
    #[serde(default)]
    pub modifiers: Vec<StatusMod>,
}

// ---------------------------------------------------------------------------------------------
// §3.4 Spells and spells

/// One spell module (tech §3.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Module")]
pub struct Module {
    /// Stable id, e.g. `"lobbed_bomb"`. Also the `card.forge.module.<id>` UI id suffix.
    pub id: String,
    pub kind: ModuleKind,
    pub pts: u8,
    #[serde(default)]
    pub param: Option<Param>,
    #[serde(default)]
    pub stats: Option<Stats>,
    #[serde(default)]
    pub mods: Vec<StatMod>,
    #[serde(default)]
    pub behaviours: Vec<Behaviour>,
    /// Legacy field name for an Apex rune. When active it raises weight to at least nine.
    #[serde(default)]
    pub ultimate_only: bool,
}

/// A module's parameter: the materials a player may bind (`Material([Water, Oil, …])`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Param {
    Material(Vec<Name>),
}

/// Delivery stats in authoring units (decimals where the spec uses them).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub damage: u16,
    /// px/tick at full power; converted to `Fx`.
    pub speed: f64,
    pub gravity_pct: u16,
    pub wind_pct: u16,
    /// Blast name, e.g. `blast: "bomb"`.
    pub blast: Option<String>,
    pub bounces: u8,
    pub cells: u16,
    pub range: u16,
    /// Width or thickness in pixels (Drill/Beam, Construct, Fault).
    pub width: u16,
    /// Terrain-removal power compared against material `hardness`.
    pub power: u8,
    /// Direct knockback or pillar launch impulse in px/tick; converted to `Fx`.
    pub impulse: f64,
    /// Optional `(material, one_in)` spawned in `1 / one_in` Air cells near a Drill/Beam corridor.
    pub edge_spawn: Option<(Name, u8)>,
}

/// Stat modifiers as authored (tech §3.4). `SpreadDeg` is converted to a binary angle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatMod {
    Copies(u8),
    SpreadDeg(u16),
    DamagePct(u16),
    ImpulsePct(u16),
    GravityPct(u16),
    CraterPct(u16),
    Bounces(u8),
    CellsPct(u16),
}

/// Behaviour modifiers (closed in code, tech §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Behaviour {
    /// Material from the module's bound parameter.
    Trail,
    Cryo,
    Dig,
    Homing {
        radius: u16,
    },
    PhaseStep {
        distance: u16,
    },
    Boomerang,
    ShedEcho,
    Vortex {
        radius: u16,
        strength: u16,
    },
    Burrow {
        distance: u16,
        width: u16,
        power: u8,
    },
    EmitGas {
        species: sim::tables::GasSpecies,
        amount: u16,
        radius: u8,
    },
    GasImpulse {
        radius: u8,
        strength: u16,
    },
}

/// One swift utility (CD §3.3 D). Its verb is a closed kind in code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Utility")]
pub struct Utility {
    /// Stable id, e.g. `"blink_step"`. Also the `btn.forge.util.<id>` UI id suffix.
    pub id: String,
    pub kind: sim::tables::UtilityKind,
    pub cooldown_turns: u8,
    #[serde(default)]
    pub range: u16,
    #[serde(default)]
    pub material: Option<Name>,
}

// ---------------------------------------------------------------------------------------------
// Calamities (CD §1.4, tech §3.5)

/// One sudden-death calamity's parameters (`calamities.ron`). Compiled to
/// `sim::tables::CalamityProps`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CalamityDef {
    /// `LavaTide(rise_px: 14, mat: Lava, warning_rounds: 1, hp_per_second: 30)`.
    LavaTide {
        rise_px: u16,
        mat: Name,
        warning_rounds: u8,
        hp_per_second: u16,
    },
}

// ---------------------------------------------------------------------------------------------
// Pre-built spellbooks (CD §3.4)

/// A pre-built spellbook as authored (`spellbooks/<name>.ron`): modules and utilities by id,
/// materials by name. Compiled to the wire form `sim::Spellbook` by [`crate::spellbooks`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Spellbook")]
pub struct SpellbookDef {
    /// Display name, 1–20 chars.
    pub name: String,
    /// The book `content::resolve` substitutes for an invalid one. Exactly one book sets it.
    #[serde(default)]
    pub default: bool,
    /// First five spells (flat slots `0..=4`).
    pub spells: Vec<SpellDef>,
    /// Last two spells (flat slots `5..=6`). The field name is retained for serialization.
    pub ultimates: Vec<SpellDef>,
    /// Utility id for the `Q` slot.
    pub swift: String,
}

/// One spell of a pre-built book. `name` is display text (not on the wire).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Spell")]
pub struct SpellDef {
    pub name: String,
    pub slots: Vec<Slot>,
}

/// A module slot: `Plain("spark_bolt")` or `Bound("flask", Oil)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Slot {
    Plain(String),
    Bound(String, Name),
}

// ---------------------------------------------------------------------------------------------
// §3.6 UGC metadata

/// Level metadata: JSON in the PNG's private `arLv` chunk and inside `LevelBlob` (tech §3.6).
///
/// Integers and strings only (enums serialise as their variant names). Field names are the
/// spec's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelMeta {
    pub format: u16,
    pub title: String,
    pub author: String,
    /// Backdrop theme id (cosmetic).
    pub theme: String,
    /// 100 = normal; presets are 65 / 100 / 135 (`GravityPreset::pct`).
    pub gravity_pct: u16,
    pub wind_profile: WindPreset,
    /// Suggested sudden death; the lobby may override. `null` = none.
    pub sudden_death: Option<Calamity>,
    /// Spawn pedestals `[x, y]`, 2..=6.
    pub spawns: Vec<[u16; 2]>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::tables::TriggerKind;

    fn parse<T: serde::de::DeserializeOwned>(s: &str) -> T {
        crate::ron_options()
            .from_str(s)
            .unwrap_or_else(|e| panic!("{e}\n{s}"))
    }

    /// The tech §3.1 example parses as written.
    #[test]
    fn material_example_parses() {
        let m: Material = parse(
            r##"Material(
              id: 17, name: "Acid", glyph: "a",
              phase: Liquid, density: 120, flow: 4, wind: 0,
              hardness: 0,
              tags: [Corrosive, Hazard],
              aux: Budget(4),
              surface: None,
              stain: Some((kind: Corroding, rate: 12)),
              contact_damage: Some((hp_per_second: 4, kind: Corrode)),
              rubble: None, collapses: false,
              render: (palette: ["#7CFC00", "#66E000", "#93FF2B", "#58C800"], emissive: 40, edge: Soft, anim: Bubble),
              obs: (priority: 8, hazard: Corrode),
            )"##,
        );
        assert_eq!(m.aux, Aux::Budget(4));
        assert_eq!(m.render.edge, Some(Name("Soft".into())));
        assert_eq!(m.obs.hazard, Some(DamageKind::Corrode));
    }

    /// Every tech §3.2 example parses as written.
    #[test]
    fn reaction_examples_parse() {
        let rs: Vec<Reaction> = parse(
            r#"[
            Reaction(a: Mat(Acid),      b: Tag(Corrodible), p: 0.08, a_aux: -1, b_becomes: Air, spawn: [(Smoke, Above, 0.1)]),
            Reaction(a: Mat(Acid),      b: Mat(Metal),      p: 0.20, a_aux: -1, b_becomes: ToxicGas),
            Reaction(a: Mat(Lava),      b: Mat(Water),      p: 0.50, a_becomes: Stone, b_becomes: Steam),
            Reaction(a: Tag(Flammable), b: Tag(Igniter),    p: 0.04, a_flag: Set(BURNING)),
            Reaction(a: Mat(Gunpowder), b: Tag(Igniter),    p: 1.00, a_becomes: Air, effect: Explode("gunpowder_cell")),
            ]"#,
        );
        assert_eq!(rs.len(), 5);
        assert_eq!(rs[0].b_becomes, Some(Name("Air".into())));
        assert_eq!(rs[3].a_flag, Some(FlagOp::Set(CellFlag::Burning)));
        assert_eq!(rs[4].effect, Some(Effect::Explode("gunpowder_cell".into())));
    }

    /// Every tech §3.4 example parses as written.
    #[test]
    fn module_examples_parse() {
        let ms: Vec<Module> = parse(
            r#"[
            Module(id: "lobbed_bomb", kind: Delivery(Lob), pts: 3,
                   stats: (damage: 24, speed: 5.5, gravity_pct: 100, wind_pct: 100, blast: "bomb", bounces: 0)),
            Module(id: "flask", kind: Delivery(Flask), pts: 2, param: Material([Water, Oil, Acid, Slime, ArcaneFlux, HexOoze, Gunpowder, Brimstone]),
                   stats: (damage: 6, cells: 90)),
            Module(id: "on_impact", kind: Trigger(OnImpact), pts: 2),
            Module(id: "timed_fuse", kind: Trigger(Timer(ticks: 90)), pts: 1),
            Module(id: "triple_cast", kind: Modifier, pts: 3,
                   mods: [Copies(3), SpreadDeg(18), DamagePct(50), CellsPct(60)]),
            Module(id: "knockback_surge", kind: Modifier, pts: 2, mods: [DamagePct(70), ImpulsePct(185)]),
            ]"#,
        );
        assert_eq!(
            ms[3].kind,
            ModuleKind::Trigger(TriggerKind::Timer { ticks: 90 })
        );
        assert_eq!(
            ms[0].stats.as_ref().and_then(|s| s.blast.clone()),
            Some("bomb".to_string())
        );
    }

    #[test]
    fn level_meta_is_plain_json() {
        let meta = LevelMeta {
            format: 1,
            title: "Gallows Bridges".into(),
            author: "Neon".into(),
            theme: "gallows_bridges".into(),
            gravity_pct: 100,
            wind_profile: WindPreset::Gusty,
            sudden_death: Some(Calamity::LavaTide),
            spawns: vec![[96, 200], [416, 200]],
        };
        let json = serde_json::to_string(&meta).unwrap();
        assert_eq!(
            json,
            r#"{"format":1,"title":"Gallows Bridges","author":"Neon","theme":"gallows_bridges","gravity_pct":100,"wind_profile":"Gusty","sudden_death":"LavaTide","spawns":[[96,200],[416,200]]}"#
        );
        assert_eq!(serde_json::from_str::<LevelMeta>(&json).unwrap(), meta);
    }

    #[test]
    fn blast_and_flags_halo_fields_parse() {
        let b: Blast = parse(
            r#"Blast(name: "bomb", radius: 11, power: 120, damage: 12, impulse: 4.8, debris: Sand, ignite_pct: 60, halo_spawn: (Ember, 6))"#,
        );
        assert_eq!(b.ignite_pct, 60);
        assert_eq!(b.halo_spawn, Some((Name("Ember".into()), 6)));

        let b_default: Blast =
            parse(r#"Blast(name: "mine", radius: 8, power: 100, damage: 10, impulse: 4.0)"#);
        assert_eq!(b_default.ignite_pct, 0);
        assert_eq!(b_default.halo_spawn, None);

        let f: FlagsDef = parse(
            r#"(burning_as: Fire, charged_as: Electricity, charge_ticks: 20, chain_blast: "gunpowder_cell")"#,
        );
        assert_eq!(f.chain_blast.as_deref(), Some("gunpowder_cell"));

        let f_default: FlagsDef =
            parse(r#"(burning_as: Fire, charged_as: Electricity, charge_ticks: 20)"#);
        assert_eq!(f_default.chain_blast, None);
    }
}
