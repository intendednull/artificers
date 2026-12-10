//! What the UI model needs from content: the compiled [`Tables`] (modules, utilities,
//! materials for palettes), the preset spellbooks, the starter arenas and the wardrobe presets.
//!
//! [`Catalog::stub`] is a small hand-built catalog for headless tests and walkers until track B
//! compiles the real content (B1/B2). Nothing in the model depends on the stub's specific rows
//! except the suites under `tests/ui/`, which name module ids.

use std::sync::Arc;

use sim::tables::{
    DeliveryKind, ModuleKind, ModuleProps, ModuleStats, TriggerKind, UtilityKind, UtilityProps,
};
use sim::{MatId, ModuleRef, Phase, Spellbook, Tables, UtilityId, WandRef};

use crate::docs::{LevelDoc, SkinDoc};

/// Content the UI reads. Plain data; shared by `Arc` so model clones stay cheap.
#[derive(Clone, Debug)]
pub struct Catalog {
    pub tables: Arc<Tables>,
    /// The six read-only presets (`tab.forge.preset.<0..5>`).
    pub presets: Vec<Spellbook>,
    /// Starter arenas for `select.lobby.map`: name and level document.
    pub arenas: Vec<(String, LevelDoc)>,
    /// Wardrobe presets, keyed by their `list.wardrobe.preset.<id>` slot name.
    pub skins: Vec<(String, SkinDoc)>,
    /// Materials a spawn may not stand on (`err.canvas.safe_footing`).
    pub hazards: Vec<MatId>,
    /// Display names of known wands (the shipped spellbooks' `WandDef::name`), matched by wand
    /// content: the HUD dock shows the name of the wand held, else its delivery module.
    pub wand_names: Vec<(sim::WandRef, String)>,
}

impl Catalog {
    /// Material id by name, if present.
    pub fn mat(&self, name: &str) -> Option<MatId> {
        self.tables
            .materials
            .iter()
            .position(|m| m.name == name)
            .and_then(|i| u8::try_from(i).ok())
            .map(MatId)
    }

    /// Module index by data id.
    pub fn module(&self, id: &str) -> Option<u8> {
        self.tables
            .modules
            .iter()
            .position(|m| m.id == id)
            .and_then(|i| u8::try_from(i).ok())
    }

    /// The display name of a wand with exactly these modules, if the catalog knows one.
    pub fn wand_name(&self, wand: &sim::WandRef) -> Option<&str> {
        self.wand_names
            .iter()
            .find(|(w, _)| w == wand)
            .map(|(_, n)| n.as_str())
    }

    /// Number of materials, including `Air`.
    pub fn material_count(&self) -> u8 {
        u8::try_from(self.tables.materials.len()).unwrap_or(u8::MAX)
    }

    /// Hand-built stand-in for compiled content (see the module docs).
    pub fn stub() -> Catalog {
        let mut t = Tables::minimal();
        let air = t.materials[0].clone();
        let bedrock = t.materials[1].clone();
        let mats: &[(&str, u8, Phase)] = &[
            ("Stone", b'#', Phase::Solid),
            ("Wood", b'W', Phase::Solid),
            ("Metal", b'M', Phase::Solid),
            ("Ice", b'I', Phase::Solid),
            ("Sand", b's', Phase::Powder),
            ("Gunpowder", b'g', Phase::Powder),
            ("Water", b'~', Phase::Liquid),
            ("Oil", b'o', Phase::Liquid),
            ("Acid", b'a', Phase::Liquid),
            ("Lava", b'L', Phase::Liquid),
            ("Slime", b'z', Phase::Liquid),
            ("HexOoze", b'h', Phase::Liquid),
            ("ArcaneFlux", b'f', Phase::Liquid),
            ("Steam", b'^', Phase::Gas),
            ("ToxicGas", b'%', Phase::Gas),
            ("Fire", b'*', Phase::Energy),
        ];
        for &(name, glyph, phase) in mats {
            let base = if phase == Phase::Gas {
                air.clone()
            } else {
                bedrock.clone()
            };
            let mut m = base;
            m.name = name.into();
            m.glyph = glyph;
            m.phase = phase;
            if phase != Phase::Solid {
                m.tags = sim::tables::MatTags::empty();
                m.hardness = 10;
                m.density = 100;
            }
            t.materials.push(m);
        }
        let names: Vec<String> = t.materials.iter().map(|m| m.name.clone()).collect();
        let id = |name: &str| {
            MatId(
                names
                    .iter()
                    .position(|m| m == name)
                    .and_then(|i| u8::try_from(i).ok())
                    .unwrap_or(0),
            )
        };
        let flask_mats: Vec<MatId> = [
            "Oil",
            "Acid",
            "Water",
            "Gunpowder",
            "Slime",
            "ArcaneFlux",
            "HexOoze",
        ]
        .iter()
        .map(|n| id(n))
        .collect();
        let module = |id: &str, kind, pts, mana, materials: Vec<MatId>| ModuleProps {
            id: id.into(),
            kind,
            pts,
            mana,
            stats: ModuleStats::default(),
            mods: Vec::new(),
            behaviours: Vec::new(),
            materials,
        };
        // Index 0 is `spark_bolt` from `Tables::minimal`.
        t.modules.extend([
            module(
                "lobbed_bomb",
                ModuleKind::Delivery(DeliveryKind::Lob),
                3,
                20,
                vec![],
            ),
            module(
                "alchemical_flask",
                ModuleKind::Delivery(DeliveryKind::Flask),
                2,
                15,
                flask_mats.clone(),
            ),
            module("bouncy", ModuleKind::Modifier, 1, 5, vec![]),
            module(
                "on_impact",
                ModuleKind::Trigger(TriggerKind::OnImpact),
                1,
                5,
                vec![],
            ),
            module("heavy_payload", ModuleKind::Modifier, 3, 10, vec![]),
            module("triple_cast", ModuleKind::Modifier, 4, 20, vec![]),
            module("material_trail", ModuleKind::Modifier, 2, 10, flask_mats),
            module(
                "arc_lightning",
                ModuleKind::Delivery(DeliveryKind::Arc),
                3,
                25,
                vec![],
            ),
        ]);
        let util = |id: &str, kind, mana, cooldown_turns| UtilityProps {
            id: id.into(),
            kind,
            mana,
            cooldown_turns,
            range: 60,
            material: None,
        };
        t.utilities.extend([
            util("blink_step", UtilityKind::Blink, 15, 2),
            util("painters_bridge", UtilityKind::Bridge, 10, 2),
            util("grapple_hook", UtilityKind::Grapple, 10, 2),
            util("cleanse_splash", UtilityKind::Cleanse, 10, 3),
        ]);
        let tables = Arc::new(t);
        let m = |name: &str| -> u8 {
            tables
                .modules
                .iter()
                .position(|x| x.id == name)
                .and_then(|i| u8::try_from(i).ok())
                .unwrap_or(0)
        };
        let wand = |mods: &[(&str, Option<MatId>)]| {
            WandRef(
                mods.iter()
                    .map(|&(n, material)| ModuleRef {
                        module: m(n),
                        material,
                    })
                    .collect(),
            )
        };
        let oil = Some(id("Oil"));
        let water = Some(id("Water"));
        let acid = Some(id("Acid"));
        let book = |name: &str, wands: [WandRef; 4], swift: u8| Spellbook {
            name: name.into(),
            wands,
            swift: UtilityId(swift),
        };
        let presets = vec![
            book(
                "Ignis",
                [
                    wand(&[("spark_bolt", None)]),
                    wand(&[("alchemical_flask", oil)]),
                    wand(&[("bouncy", None), ("lobbed_bomb", None)]),
                    wand(&[("material_trail", oil), ("spark_bolt", None)]),
                ],
                1,
            ),
            book(
                "Volta",
                [
                    wand(&[("arc_lightning", None)]),
                    wand(&[("alchemical_flask", water)]),
                    wand(&[("spark_bolt", None)]),
                    wand(&[("triple_cast", None), ("spark_bolt", None)]),
                ],
                0,
            ),
            book(
                "Vial",
                [
                    wand(&[("alchemical_flask", acid)]),
                    wand(&[("alchemical_flask", oil)]),
                    wand(&[("spark_bolt", None)]),
                    wand(&[
                        ("bouncy", None),
                        ("alchemical_flask", oil),
                        ("on_impact", None),
                        ("spark_bolt", None),
                    ]),
                ],
                4,
            ),
            book(
                "Terra",
                [
                    wand(&[("heavy_payload", None), ("lobbed_bomb", None)]),
                    wand(&[("spark_bolt", None)]),
                    wand(&[("lobbed_bomb", None)]),
                    wand(&[("bouncy", None), ("spark_bolt", None)]),
                ],
                2,
            ),
            book(
                "Jinx",
                [
                    wand(&[("alchemical_flask", Some(id("HexOoze")))]),
                    wand(&[("spark_bolt", None)]),
                    wand(&[("bouncy", None), ("lobbed_bomb", None)]),
                    wand(&[("arc_lightning", None)]),
                ],
                3,
            ),
            book(
                "Glacier",
                [
                    wand(&[("alchemical_flask", water)]),
                    wand(&[("spark_bolt", None)]),
                    wand(&[("lobbed_bomb", None)]),
                    wand(&[("bouncy", None), ("bouncy", None), ("spark_bolt", None)]),
                ],
                0,
            ),
        ];
        let stone = id("Stone");
        let arenas = [
            "Drowned Apothecary",
            "Copper Foundry",
            "Obsidian Reliquary",
            "Gallows Bridges",
            "Frozen Caldera",
            "Gaslamp Spires",
        ]
        .iter()
        .enumerate()
        .map(|(i, n)| ((*n).to_owned(), LevelDoc::starter(stone, i as u8)))
        .collect();
        let skins = crate::docs::SKIN_PRESETS
            .iter()
            .enumerate()
            .map(|(i, n)| ((*n).to_owned(), SkinDoc::preset(i as u8)))
            .collect();
        let hazards = vec![id("Lava"), id("Acid")];
        Catalog {
            tables,
            presets,
            arenas,
            skins,
            hazards,
            wand_names: Vec::new(),
        }
    }
}
