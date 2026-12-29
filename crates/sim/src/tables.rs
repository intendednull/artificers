//! Compiled, integer-only content tables (tech §3, D10).
//!
//! `Tables` is defined here, in layer 0, because [`crate::Sim::new`] takes `Arc<Tables>` and the
//! sim may not depend on `content`. The `content` crate parses and validates the RON authoring
//! form, converts every decimal to fixed point once, and builds this struct; it re-exports it as
//! `content::Tables`.
//!
//! Data tunes numbers and composition; **new verbs need code** (D10). The closed sets here
//! (phases, tags, status kinds, delivery/trigger/behaviour kinds, effects, utilities) are code;
//! adding a variant is a sim change and bumps `SIM_VERSION`.
//!
//! Names (`name` fields) are for events, the LLM interface and errors. The sim never branches on
//! them.

mod vapor;
use serde::{Deserialize, Serialize};
pub use vapor::{
    Condensation, FieldContact, FieldReactions, HeatResponse, VaporChannel, VaporForm,
};

use crate::{
    Angle, Calamity, CellFlags, DamageKind, Fx, MatId, ModuleRef, Phase, SfxClass, SpellRef,
    Spellbook, UtilityId,
};

/// All compiled content the sim runs on. Not part of snapshots; identified by `content_hash`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tables {
    /// Hash of the compiled tables (computed by `content`). Feeds [`crate::sim_id`].
    pub content_hash: u64,
    pub piece_sets: Vec<crate::pieces::Set>,
    /// Indexed by `MatId.0`; `materials[0]` is `Air`. At most [`MatId::LIMIT`] entries.
    pub materials: Vec<MatProps>,
    pub reactions: ReactionTable,
    /// Indexed by `StatusKind as usize`; one row per kind.
    pub statuses: Vec<StatusProps>,
    /// Indexed by `ModuleRef.module`.
    pub modules: Vec<ModuleProps>,
    /// Indexed by `UtilityId.0`.
    pub utilities: Vec<UtilityProps>,
    /// Named parameter blocks for `Explode` / `FlashFill` (tech §3.2 `blasts.ron`), by index.
    pub blasts: Vec<BlastProps>,
    /// What the `BURNING` and `CHARGED` cell flags stand in for (tech §2.3).
    pub flags: FlagRules,
    /// Sudden-death parameters (`content/calamities.ron`), at most one row per [`Calamity`].
    /// A calamity with no row is unavailable.
    pub calamities: Vec<CalamityProps>,
    /// Audio class names (`content/sfx.ron`); index = [`SfxClass`], at most
    /// [`crate::TickStats::CLASSES`]. In the tables (and so in `content_hash`) so the audio
    /// director resolves classes by name and editing `audio.ron` cannot change `sim_id`.
    pub sfx_classes: Vec<String>,
    /// The loadout `content::resolve` substitutes for an invalid one (tech §4.4). Must itself
    /// pass `validate_spellbook`; being in the tables, it is covered by `content_hash`.
    pub default_spellbook: Spellbook,
}

impl Tables {
    /// Properties of `mat`, or `None` if the id is out of range.
    pub fn mat(&self, mat: MatId) -> Option<&MatProps> {
        self.materials.get(usize::from(mat.0))
    }

    /// Parameters of `calamity`, or `None` if the content does not provide it.
    pub fn calamity(&self, calamity: Calamity) -> Option<&CalamityProps> {
        self.calamities.iter().find(|c| c.calamity() == calamity)
    }

    /// The hash these tables should carry in [`Tables::content_hash`]: `xxh3_64` of their
    /// `postcard` encoding with `content_hash` set to 0. `content::compile` stores it; anything
    /// that builds tables by hand may call it too.
    pub fn compute_content_hash(&self) -> u64 {
        let mut t = self.clone();
        t.content_hash = 0;
        let bytes = postcard::to_allocvec(&t).unwrap_or_default();
        xxhash_rust::xxh3::xxh3_64(&bytes)
    }

    /// Minimal tables for tests and stubs: `Air` (0), an indestructible solid `Bedrock` (1), one
    /// delivery module (`spark_bolt`, 1 pt), one utility (`gust_wave`), and a default spellbook
    /// of four spark bolts.
    pub fn minimal() -> Tables {
        let air = MatProps {
            name: "Air".into(),
            glyph: b'.',
            phase: Phase::Gas,
            density: 0,
            flow: 0,
            wind: 0,
            hardness: 0,
            tags: MatTags::empty(),
            aux: AuxRole::None,
            surface: None,
            stain: None,
            contact_damage: None,
            burn: None,
            rubble: None,
            collapses: false,
            keep_out: 0,
            obs_priority: 0,
        };
        let bedrock = MatProps {
            name: "Bedrock".into(),
            glyph: b'B',
            phase: Phase::Solid,
            density: 255,
            hardness: 255,
            tags: MatTags::ANCHOR,
            surface: Some(Surface {
                friction: 20,
                bounce: 0,
            }),
            obs_priority: 1,
            ..air.clone()
        };
        Tables {
            content_hash: 0,
            piece_sets: Vec::new(),
            materials: vec![air, bedrock],
            reactions: ReactionTable::empty(2),
            statuses: Vec::new(),
            modules: vec![ModuleProps {
                id: "spark_bolt".into(),
                kind: ModuleKind::Delivery(DeliveryKind::Bolt),
                pts: 1,
                stats: ModuleStats {
                    damage: 12,
                    ..ModuleStats::default()
                },
                mods: Vec::new(),
                behaviours: Vec::new(),
                materials: Vec::new(),
                ultimate_only: false,
            }],
            utilities: vec![UtilityProps {
                id: "gust_wave".into(),
                kind: UtilityKind::Gust,
                cooldown_turns: 1,
                range: 70,
                material: None,
            }],
            blasts: Vec::new(),
            flags: FlagRules::NONE,
            calamities: Vec::new(),
            sfx_classes: Vec::new(),
            default_spellbook: Spellbook {
                name: "Default".into(),
                spell_names: Default::default(),
                spells: core::array::from_fn(|_| {
                    SpellRef(vec![ModuleRef {
                        module: 0,
                        material: None,
                    }])
                }),
                ultimates: core::array::from_fn(|_| {
                    SpellRef(vec![ModuleRef {
                        module: 0,
                        material: None,
                    }])
                }),
                swift: UtilityId(0),
            },
        }
    }
}

/// One material, compiled (tech §3.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatProps {
    pub name: String,
    /// ASCII glyph shared by CA test fixtures and the LLM map (tech §5.2).
    pub glyph: u8,
    pub phase: Phase,
    /// Heavier displaces lighter by swapping.
    pub density: u8,
    /// Liquids: max sideways spread per tick, in cells.
    pub flow: u8,
    /// Wind response; 0 = ignores wind.
    pub wind: u8,
    /// Blast resistance; 255 = indestructible.
    pub hardness: u8,
    pub tags: MatTags,
    pub aux: AuxRole,
    /// Solids: footing properties.
    pub surface: Option<Surface>,
    /// Stain applied to artificers in contact.
    pub stain: Option<StainProps>,
    pub contact_damage: Option<ContactDamage>,
    /// How a `BURNING` cell of this material burns. `None`: the material cannot hold the flag
    /// (a `Set(BURNING)` on it is ignored). Materials with `Some` must have [`AuxRole::None`]:
    /// the burn timer lives in `aux`.
    pub burn: Option<Burn>,
    /// Powder this solid shatters into (`Shatter` cell rule, terrain-flux-spec §3.1).
    pub rubble: Option<MatId>,
    pub collapses: bool,
    /// Extra `Fill` keep-out margin in px around rival-team Artificers (terrain-flux-spec §3.3).
    /// `0` = ordinary 2 px guard for everyone; e.g. Metal `18`.
    #[serde(default)]
    pub keep_out: u8,
    /// Downsampling priority for the LLM map; higher wins a block (tech §5.2).
    pub obs_priority: u8,
}

bitflags::bitflags! {
    /// Compiled material tags. Reaction rules over tags are expanded into the pair table at
    /// compile time; the sim reads tags only where code needs a class (conduction, anchors …).
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[repr(transparent)]
    pub struct MatTags: u32 {
        const FLAMMABLE   = 1 << 0;
        const IGNITER     = 1 << 1;
        const CONDUCTIVE  = 1 << 2;
        const CORROSIVE   = 1 << 3;
        const CORRODIBLE  = 1 << 4;
        const HAZARD      = 1 << 5;
        const MELTABLE    = 1 << 6;
        const EXPLOSIVE   = 1 << 7;
        const SLIPPERY    = 1 << 8;
        const BOUNCY      = 1 << 9;
        /// Collapse anchor (Bedrock, tech §2.5).
        const ANCHOR      = 1 << 10;
        /// Solid that projectiles with the `Dig` behaviour pass through.
        const SOFT        = 1 << 11;
        /// Spells that place it wait at least [`crate::LAVA_FLOOR_TICKS`], whatever it does to
        /// whoever stands in it.
        const LONG_WAIT   = 1 << 12;
    }
}

/// What a cell's `aux` byte means for this material (tech §2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuxRole {
    None,
    /// Remaining lifetime in ticks, drawn in `min..=max` at creation; becomes `on_expire` at 0.
    Lifetime {
        min: u8,
        max: u8,
        on_expire: MatId,
    },
    /// Corrosion budget: reactions with `a_aux: -1` spend it; the cell becomes `Air` at 0.
    Budget(u8),
    /// Memoryless lifetime for lingering gases: each tick the cell is updated it becomes
    /// `on_expire` with probability `p / 65 536` (mean life `65 536 / p` ticks; `p = 1` is about
    /// 18 minutes). `aux` is unused. Use this instead of `Lifetime` when a cloud must outlast a
    /// turn.
    Decay {
        p: u16,
        on_expire: MatId,
    },
}

/// How a `BURNING` cell burns (tech §2.3; CD §2.2 "Wood + Fire"). The cell keeps its material
/// while burning; the timer is its `aux`, drawn in `ticks_min..=ticks_max` when the flag is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Burn {
    pub ticks_min: u8,
    pub ticks_max: u8,
    /// What the cell becomes when the timer runs out (e.g. Wood → Ember, Oil → Air).
    pub becomes: MatId,
    /// Per-tick chance (of 65 536) to put a [`FlagRules::burning_as`] cell into an `Air`
    /// 4-neighbour, upward first.
    pub flame_p: u16,
    /// Per-tick chance (of 65 536) to put `smoke` into the `Air` cell above.
    pub smoke_p: u16,
    pub smoke: Option<MatId>,
    /// Whether a reaction can put this cell out: when `false`, a rule matched through the
    /// `BURNING` stand-in leaves the flag alone (its `*_becomes` on that side is ignored), so
    /// water does not douse it. Oil `false` (a slick on water burns to the waterline, CD §2.2
    /// "Napalm Pond"), Wood `true`.
    pub dousable: bool,
}

/// What the `BURNING` / `CHARGED` flags stand in for (tech §2.3).
///
/// Reaction lookup for a cell pair tries, first hit wins: `(stand-in a, stand-in b)`,
/// `(stand-in a, b)`, `(a, stand-in b)`, `(a, b)`, where "stand-in x" exists only for a flagged
/// cell (`BURNING` first, then `CHARGED`). When a rule matched through a stand-in, its
/// `*_becomes` on that side **clears the flag** (unless [`Burn::dousable`] is false) and keeps the material (water douses burning
/// wood instead of deleting it); `*_becomes` equal to the stand-in itself and `*_aux` on that side
/// are ignored. Flag ops still apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagRules {
    /// Usually `Fire`. `MatId::AIR` = no stand-in. Also the material explosions flash into.
    pub burning_as: MatId,
    /// Usually `Electricity`. `MatId::AIR` = no stand-in.
    pub charged_as: MatId,
    /// Ticks a cell stays `CHARGED` after a `Conduct` reaches it (timer in `aux`; conductive
    /// materials must have [`AuxRole::None`]).
    pub charge_ticks: u8,
    /// Blast index queued for secondary detonations when an explosion touches an `EXPLOSIVE`
    /// cell (tech §3.2). `None` = no secondary blast queued.
    #[serde(default)]
    pub chain_blast: Option<u8>,
    /// Graded carving shortfall band (terrain-flux-spec §3.2): blasts up to `graded_band - 1`
    /// short on power carve a proportionally smaller crater; `>= graded_band` leaves cells
    /// untouched. Default `40`.
    #[serde(default = "default_graded_band")]
    pub graded_band: u8,
}

const fn default_graded_band() -> u8 {
    40
}

impl FlagRules {
    pub const NONE: FlagRules = FlagRules {
        burning_as: MatId::AIR,
        charged_as: MatId::AIR,
        charge_ticks: 0,
        chain_blast: None,
        graded_band: 40,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surface {
    pub friction: u8,
    pub bounce: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StainProps {
    pub kind: StatusKind,
    /// Gauge points per contact tick.
    pub rate: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactDamage {
    /// Health lost in each [`crate::DAMAGE_TICK`] spent touching it, before the player's statuses.
    pub per_tick: u16,
    pub kind: DamageKind,
}

/// The same contact vocabulary is used for material and vapor forms.
/// Discriminants are bit positions in a compiled contact. A phase exchange
/// can transfer heat in both directions in one sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ReactionVerb {
    Heat,
    Chill,
    Douse,
    Corrode,
    Conduct,
    Ignite,
    Detonate,
    Signature,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionVerbs(u8);

impl ReactionVerbs {
    pub const fn contains(self, verb: ReactionVerb) -> bool {
        self.0 & (1 << verb as u8) != 0
    }

    pub fn iter(self) -> impl Iterator<Item = ReactionVerb> {
        use ReactionVerb::*;
        [
            Heat, Chill, Douse, Corrode, Conduct, Ignite, Detonate, Signature,
        ]
        .into_iter()
        .filter(move |&verb| self.contains(verb))
    }
}

impl From<ReactionVerb> for ReactionVerbs {
    fn from(verb: ReactionVerb) -> Self {
        Self(1 << verb as u8)
    }
}

impl FromIterator<ReactionVerb> for ReactionVerbs {
    fn from_iter<I: IntoIterator<Item = ReactionVerb>>(iter: I) -> Self {
        Self(iter.into_iter().fold(0, |bits, v| bits | (1 << v as u8)))
    }
}

/// The dense `N×N` reaction pair table (tech §2.4, §3.2). Entry `(a, b)` applies when a cell of
/// `a` samples a neighbour of `b`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionTable {
    /// `N`: the number of materials.
    pub n: u8,
    /// `n * n` entries, row-major by `a`.
    pub rules: Vec<Option<ReactionRule>>,
    /// Vapor products and contacts for the same materials.
    pub field: FieldReactions,
}

impl ReactionTable {
    pub fn empty(n: u8) -> ReactionTable {
        ReactionTable {
            n,
            rules: vec![None; usize::from(n) * usize::from(n)],
            field: FieldReactions::default(),
        }
    }

    /// The rule for `(a, b)`, or `None` (also for out-of-range ids).
    pub fn get(&self, a: MatId, b: MatId) -> Option<&ReactionRule> {
        if a.0 >= self.n || b.0 >= self.n {
            return None;
        }
        self.rules
            .get(usize::from(a.0) * usize::from(self.n) + usize::from(b.0))?
            .as_ref()
    }
}

/// A contact can name a vapor directly without allocating a fake cell
/// material. Vapor ids are the Element material (Air for bare Gas).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReactionProduct {
    Pixel(MatId),
    Vapor(MatId),
}

impl ReactionProduct {
    /// The underlying pixel when a reaction consumes a cell.
    pub const fn pixel(self) -> MatId {
        match self {
            Self::Pixel(m) => m,
            Self::Vapor(_) => MatId::AIR,
        }
    }
}

/// One compiled reaction (tech §3.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionRule {
    /// Empty only for the legacy fixture and explicit migration checks.
    pub verbs: ReactionVerbs,
    /// Probability per sample as a threshold out of 65 536: fires when `rng & 0xFFFF < p`.
    /// `p = 65 535` is treated as certain (`1.00` in RON).
    pub p: u16,
    pub a_becomes: Option<ReactionProduct>,
    pub b_becomes: Option<ReactionProduct>,
    pub a_flag: Option<FlagOp>,
    pub b_flag: Option<FlagOp>,
    /// Added to the cell's `aux` (e.g. `-1` spends one unit of corrosion budget).
    pub a_aux: i8,
    pub b_aux: i8,
    pub spawn: Vec<SpawnRule>,
    pub effect: Option<ReactionEffect>,
    /// Audio class counted in `TickStats` when this fires.
    pub sfx: Option<SfxClass>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlagOp {
    Set(CellFlags),
    Clear(CellFlags),
}

/// A by-product cell spawned by a reaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnRule {
    pub product: ReactionProduct,
    pub at: SpawnAt,
    /// Probability threshold out of 65 536, as [`ReactionRule::p`].
    pub p: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpawnAt {
    Above,
    Below,
    /// The first `Air` 4-neighbour in a fixed order.
    Adjacent,
}

/// The closed effect set a reaction may enqueue (tech §2.6 step 4). Parameters by index into
/// [`Tables::blasts`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReactionEffect {
    Explode {
        blast: u8,
    },
    /// Flood current through connected conductive cells, within caps.
    Conduct,
    /// Ignite a connected gas cloud at once.
    FlashFill {
        blast: u8,
    },
    Warp,
    Polymorph,
}

/// A named blast parameter block (tech §3.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlastProps {
    pub name: String,
    /// Crater radius in pixels.
    pub radius: u16,
    /// Compared against material `hardness`.
    pub power: u8,
    pub damage: u16,
    pub impulse: Fx,
    /// Powder left at crater rims, if any.
    pub debris: Option<MatId>,
    /// Percentage (0..=100) chance to set `BURNING` on burnable cells in the halo
    /// (`radius < d <= radius + 2`). `0` = off.
    #[serde(default)]
    pub ignite_pct: u8,
    /// Halo air-cell spawn `(mat, one_in)`: puts `mat` in `1 / one_in` air cells in the halo
    /// (`radius < d <= radius + 2`). `None` = off.
    #[serde(default)]
    pub halo_spawn: Option<(MatId, u8)>,
    /// When `true`, expands as a shatter wave (8 px/tick, cap 88 px) turning solids with `rubble`
    /// into 30% Air + 70% rubble instead of carving (terrain-flux-spec §4.4).
    #[serde(default)]
    pub shatter: bool,
}

/// Sky materials, timing and impact strength of the Alchemical Storm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StormProps {
    pub acid: MatId,
    pub oil: MatId,
    pub ember: MatId,
    pub fire: MatId,
    pub current: MatId,
    pub meteor: u8,
    pub live_seconds: [u16; 3],
    pub crown_seconds: [u16; 3],
    pub rain_period: u16,
    pub bolt_radius: u16,
    pub bolt_damage: u16,
    pub meteor_power: u16,
    pub lethal_hits: u16,
}

/// Parameters of one sudden-death calamity (CD §1.4), run by the director at `TurnResolve`.
///
/// Closed like [`Calamity`]: a variant per calamity, its numbers open in data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CalamityProps {
    AlchemicalStorm(StormProps),
    /// Rising Lava Tide: a bottom plane of real `mat` cells rises `rise_px` rows per round.
    LavaTide {
        rise_px: u16,
        mat: MatId,
        /// Rounds of warning (rumble) before the first rise.
        warning_rounds: u8,
        /// Burn damage of the risen tide in each [`crate::DAMAGE_TICK`]. Not the material's own.
        per_tick: u16,
    },
}

impl CalamityProps {
    pub const fn calamity(&self) -> Calamity {
        match self {
            Self::AlchemicalStorm(_) => Calamity::AlchemicalStorm,
            CalamityProps::LavaTide { .. } => Calamity::LavaTide,
        }
    }
}

/// Artificer statuses and stains (CD §2.3). Closed: polymorph's hitbox and input restriction are
/// code keyed off the kind (tech §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StatusKind {
    Wet,
    Oiled,
    Burning,
    Corroding,
    Slimed,
    Choking,
    Chilled,
    Shocked,
    Polymorphed,
}

/// One status, compiled (tech §3.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusProps {
    pub kind: StatusKind,
    /// Stain gauge (0..=100) at which the status takes hold.
    pub threshold: u8,
    pub duration_turns: u8,
    pub modifiers: Vec<StatusMod>,
}

/// Closed list of status modifiers (tech §3.3). Percentages are signed deltas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusMod {
    MoveSpeedPct(i16),
    HoverEfficiencyPct(i16),
    DamageTakenPct {
        kind: DamageKind,
        pct: i16,
    },
    /// Health lost in each [`crate::DAMAGE_TICK`]: during the victim's own turns, and always in Live.
    DamagePerTick(u16),
    /// The status ends after taking at least this much damage in one hit.
    BreaksOnDamage(u16),
    /// Immune to re-application for this many turns after it ends.
    ImmunityAfter(u8),
}

/// One spell module, compiled (tech §3.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleProps {
    /// Stable data id, e.g. `"lobbed_bomb"`.
    pub id: String,
    pub kind: ModuleKind,
    /// Complexity points.
    pub pts: u8,
    pub stats: ModuleStats,
    pub mods: Vec<StatMod>,
    pub behaviours: Vec<Behaviour>,
    /// Allowed bound materials; empty = the module takes no material parameter.
    pub materials: Vec<MatId>,
    /// True if this module may only be placed in Ultimate slots (`5..=6`).
    #[serde(default)]
    pub ultimate_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModuleKind {
    Delivery(DeliveryKind),
    Trigger(TriggerKind),
    Modifier,
}

/// Shapes created by [`DeliveryKind::Construct`] (terrain-flux-spec §4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConstructShape {
    Bridge,
    Pillar,
    Boulder,
    Dome,
}

/// Closed set of delivery kinds (tech §3.4, terrain-flux-spec §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryKind {
    Bolt,
    Lob,
    Flask,
    Brush,
    Arc,
    Saw,
    Drill,
    Mine,
    Transmute,
    Construct(ConstructShape),
    Fault,
    Paint,
}

/// Closed set of trigger kinds (tech §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerKind {
    OnImpact,
    Timer { ticks: u16 },
    Apex,
    OnBounce,
}

/// Delivery stats. Fields a kind does not use are 0 / `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleStats {
    pub damage: u16,
    /// Launch speed at full power, px/tick in [`Fx`].
    pub speed: Fx,
    pub gravity_pct: u16,
    pub wind_pct: u16,
    pub blast: Option<u8>,
    pub bounces: u8,
    /// Cells released (Flask, Brush).
    pub cells: u16,
    /// Reach, length, height or radius in pixels (Arc, Drill, Mine, Transmute, Construct, Fault).
    pub range: u16,
    /// Width or wall thickness in pixels (Drill/Beam, Construct, Fault; terrain-flux-spec §4).
    #[serde(default)]
    pub width: u16,
    /// Terrain-removal power compared against material `hardness` (Drill/Beam, Fault).
    #[serde(default)]
    pub power: u8,
    /// Direct knockback or pillar launch impulse in [`Fx`] (Drill/Beam, Pillar).
    #[serde(default)]
    pub impulse: Fx,
    /// Optional `(mat, one_in)` spawned in `1 / one_in` Air cells within 2 px of a Drill/Beam
    /// corridor edge (terrain-flux-spec §4.2).
    #[serde(default)]
    pub edge_spawn: Option<(MatId, u8)>,
}

/// Data-open stat modifiers (tech §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatMod {
    Copies(u8),
    /// Total fan spread across all copies.
    Spread(Angle),
    DamagePct(u16),
    ImpulsePct(u16),
    GravityPct(u16),
    CraterPct(u16),
    Bounces(u8),
    CellsPct(u16),
}

/// Closed set of simulated gas fluid species (`crates/sim/src/sim/gas.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GasSpecies {
    /// Creeping volatile vapor: mild sink, slow expansion, explosive combustion wave when ignited.
    Miasma,
    /// Heavy caustic fog: strong sink into craters/trenches, conducts lightning, boils to steam.
    Brine,
    /// Buoyant arcane haze: strong rise to ceilings, lifts actors/projectiles, freezes to snow.
    Ether,
    /// Pressurized expanding steam: mild rise, strong outward knockback, mild scald.
    Steam,
}

/// Closed set of behaviour modifiers (tech §3.4). `Trail` takes its material from the
/// module's `ModuleRef.material`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Behaviour {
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
    /// Emits a gas fluid cloud of `species` on impact/detonation.
    EmitGas {
        species: GasSpecies,
        amount: u16,
        radius: u8,
    },
    /// Injects a radial wind/pressure burst into the gas field (carrying and dispersing clouds).
    GasImpulse {
        radius: u8,
        strength: u16,
    },
}

/// One swift utility, compiled (CD §3.3 D).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UtilityProps {
    pub id: String,
    pub kind: UtilityKind,
    pub cooldown_turns: u8,
    /// Reach or size in pixels, per kind.
    pub range: u16,
    /// Material painted (Painter's Bridge). The spellbook wire form has no material slot for
    /// the swift utility, so Wood and Ice bridges are two utility rows.
    pub material: Option<MatId>,
}

/// Closed set of utility verbs (CD §3.3 D).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UtilityKind {
    Blink,
    Bridge,
    Grapple,
    Gust,
    Cleanse,
}
