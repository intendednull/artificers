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
use sim::{MatId, ModuleRef, Phase, SpellRef, Spellbook, Tables, UtilityId};

use crate::docs::{LevelDoc, SkinDoc};

/// Name of a book that was just added, until the player gives it another.
pub const NEW_BOOK: &str = "New book";

/// Content the UI reads. Plain data; shared by `Arc` so model clones stay cheap.
#[derive(Clone, Debug)]
pub struct Catalog {
    pub tables: Arc<Tables>,
    /// The ready-made books, which open the player's list ([`crate::codex`]).
    pub presets: Vec<Spellbook>,
    /// Starter arenas for `select.lobby.map`: name and level document.
    pub arenas: Vec<(String, LevelDoc)>,
    /// Wardrobe presets, keyed by their `list.wardrobe.preset.<id>` slot name.
    pub skins: Vec<(String, SkinDoc)>,
    /// Materials a spawn may not stand on (`err.canvas.safe_footing`).
    pub hazards: Vec<MatId>,
    /// Display names of known spells (the shipped spellbooks' `SpellDef::name`), matched by spell
    /// content. Preserve one complete group of seven in authored order for
    /// each starter. Different books may give the same recipe different names.
    pub spell_names: Vec<(sim::SpellRef, String)>,
    /// Name, recipes and titles of ready-made books from before their recipes changed, so that a player's
    /// old copy keeps its spell names. For names only (`content::starter::former_books`).
    pub former_names: Vec<(String, Vec<(sim::SpellRef, String)>)>,
}

impl Catalog {
    /// An added book teaches the five emitters without consuming most
    /// of the budget. Keep the independent preset ladder intact.
    pub(crate) fn fresh_book(&self) -> Spellbook {
        let build = || {
            let rune = |id: &str, material| {
                Some(ModuleRef {
                    module: self.module(id)?,
                    material,
                })
            };
            let ball = rune("ball", None)?;
            let gas = rune("gas", None)?;
            let mut book = self.tables.default_spellbook.clone();
            book.spells = [
                SpellRef(vec![ball]),
                SpellRef(vec![rune("line", None)?, rune("dig", None)?]),
                SpellRef(vec![gas]),
                SpellRef(vec![rune("brush", Some(self.mat("Stone")?))?]),
                SpellRef(vec![rune("liquid", Some(self.mat("Water")?))?]),
            ];
            book.ultimates = [
                SpellRef(vec![ball, rune("explosive", None)?]),
                SpellRef(vec![
                    ball,
                    rune("on_impact", None)?,
                    gas,
                    rune("element", Some(self.mat("Acid")?))?,
                ]),
            ];
            sim::validate_spellbook(&self.tables, &book).ok()?;
            Some(book)
        };
        let mut book = build().unwrap_or_else(|| self.tables.default_spellbook.clone());
        book.name = NEW_BOOK.into();
        book
    }

    /// The ready-made book with this name, as it is today.
    pub fn ready_made(&self, name: &str) -> Option<&Spellbook> {
        self.presets.iter().find(|b| b.name == name)
    }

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

    /// The display name of a spell with exactly these modules, if the catalog knows one.
    pub fn spell_name(&self, wand: &sim::SpellRef) -> Option<&str> {
        self.spell_names
            .iter()
            .find(|(w, _)| w == wand)
            .map(|(_, n)| n.as_str())
    }

    /// Explicit labels belong to their slot. Authored titles belong to
    /// starters, including renamed copies, and stay on unchanged recipes.
    /// Unrelated custom spells can share the same ingredients.
    pub fn spell_name_at<'a>(&'a self, book: &'a Spellbook, slot: u8) -> Option<&'a str> {
        let (spell, _) = book.slot(slot)?;
        let index = usize::from(slot);
        let title = &book.spell_names[index];
        if Spellbook::display_name_ok(title) {
            return Some(title);
        }
        let now = self.spell_names.chunks_exact(sim::SLOTS);
        let now = now.zip(self.presets.iter().map(|p| p.name.as_str()));
        let former = self.former_names.iter();
        now.chain(former.map(|(name, set)| (set.as_slice(), name.as_str())))
            .filter(|(set, name)| {
                book.name == *name
                    || book.name.strip_suffix(" (Custom)") == Some(*name)
                    || set
                        .iter()
                        .zip(book.spells.iter().chain(&book.ultimates))
                        .filter(|((recipe, _), current)| recipe == *current)
                        .count()
                        > sim::SLOTS / 2
            })
            .find_map(|(set, _)| {
                if set[index].0 == *spell {
                    Some(set[index].1.as_str())
                } else {
                    set.iter()
                        .find(|(s, _)| s == spell)
                        .map(|(_, name)| name.as_str())
                }
            })
    }

    /// Remember the titles of ready-made books whose recipes have changed since.
    pub fn with_former_names(mut self) -> Result<Catalog, String> {
        self.former_names = content::starter::former_books(&self.tables)?
            .into_iter()
            .map(|(book, titles)| {
                let spells = book.spells.into_iter().chain(book.ultimates);
                (book.name, spells.zip(titles).collect())
            })
            .collect();
        Ok(self)
    }

    /// A custom title like “Breach” cannot give a plain Ball the
    /// starter's tunnelling instructions.
    pub(crate) fn breach_hint(&self, spell: &SpellRef, name: &str) -> Option<&'static str> {
        crate::keywords::breach_hint(name).filter(|_| {
            let former = self.former_names.iter().flat_map(|(_, set)| set);
            self.spell_names
                .iter()
                .chain(former)
                .any(|(s, label)| s == spell && label == name)
        })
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
                m.tags = match name {
                    "Gunpowder" => sim::tables::MatTags::EXPLOSIVE,
                    "Acid" | "Lava" | "Fire" => sim::tables::MatTags::HAZARD,
                    _ => sim::tables::MatTags::empty(),
                };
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
        let module = |id: &str, kind, pts, materials: Vec<MatId>, ultimate_only| ModuleProps {
            id: id.into(),
            kind,
            pts,
            stats: ModuleStats::default(),
            mods: Vec::new(),
            behaviours: Vec::new(),
            materials,
            ultimate_only,
        };
        // Index 0 is `spark_bolt` from `Tables::minimal`.
        t.modules.extend([
            module(
                "lobbed_bomb",
                ModuleKind::Delivery(DeliveryKind::Lob),
                3,
                vec![],
                false,
            ),
            module(
                "alchemical_flask",
                ModuleKind::Delivery(DeliveryKind::Flask),
                2,
                flask_mats.clone(),
                false,
            ),
            module("bouncy", ModuleKind::Modifier, 1, vec![], false),
            module(
                "on_impact",
                ModuleKind::Trigger(TriggerKind::OnImpact),
                1,
                vec![],
                false,
            ),
            module("heavy_payload", ModuleKind::Modifier, 3, vec![], false),
            module("triple_cast", ModuleKind::Modifier, 4, vec![], false),
            module("material_trail", ModuleKind::Modifier, 2, flask_mats, false),
            module(
                "arc_lightning",
                ModuleKind::Delivery(DeliveryKind::Arc),
                3,
                vec![],
                false,
            ),
            // Test both a dormant Apex modifier and a shot below the weight floor.
            module("apex_nova", ModuleKind::Modifier, 4, vec![], true),
            module(
                "apex_meteor",
                ModuleKind::Delivery(DeliveryKind::Lob),
                5,
                vec![],
                true,
            ),
        ]);
        // Match the shipped role. A modifier is a fork when it creates
        // multiple rays, regardless of which book or filter is selected.
        t.modules[6].mods = vec![
            sim::tables::StatMod::Copies(3),
            sim::tables::StatMod::Spread(3277),
        ];
        let util = |id: &str, kind, cooldown_turns| UtilityProps {
            id: id.into(),
            kind,
            cooldown_turns,
            range: 60,
            material: None,
        };
        t.utilities.extend([
            util("blink_step", UtilityKind::Blink, 2),
            util("painters_bridge", UtilityKind::Bridge, 2),
            util("grapple_hook", UtilityKind::Grapple, 2),
            util("cleanse_splash", UtilityKind::Cleanse, 3),
        ]);
        // Mix an opening cooldown with ready spells in the stub catalog.
        t.default_spellbook.spells[4] = SpellRef(vec![
            ModuleRef {
                module: 6, // triple_cast (4 pts)
                material: None,
            },
            ModuleRef {
                module: 0, // spark_bolt (1 pt)
                material: None,
            },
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
        let spell = |mods: &[(&str, Option<MatId>)]| {
            SpellRef(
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
        let bolt = || spell(&[("spark_bolt", None)]);
        let book = |name: &str, wands: [SpellRef; 4], swift: u8| Spellbook {
            name: name.into(),
            spell_names: Default::default(),
            spells: [
                wands[0].clone(),
                wands[1].clone(),
                wands[2].clone(),
                wands[3].clone(),
                bolt(),
            ],
            ultimates: [bolt(), bolt()],
            swift: UtilityId(swift),
        };
        let presets = vec![
            book(
                "Ignis",
                [
                    spell(&[("spark_bolt", None)]),
                    spell(&[("alchemical_flask", oil)]),
                    spell(&[("bouncy", None), ("lobbed_bomb", None)]),
                    spell(&[("material_trail", oil), ("spark_bolt", None)]),
                ],
                1,
            ),
            book(
                "Volta",
                [
                    spell(&[("arc_lightning", None)]),
                    spell(&[("alchemical_flask", water)]),
                    spell(&[("spark_bolt", None)]),
                    spell(&[("triple_cast", None), ("spark_bolt", None)]),
                ],
                0,
            ),
            book(
                "Vial",
                [
                    spell(&[("alchemical_flask", acid)]),
                    spell(&[("alchemical_flask", oil)]),
                    spell(&[("spark_bolt", None)]),
                    spell(&[
                        ("bouncy", None),
                        ("alchemical_flask", oil),
                        ("on_impact", None),
                        ("spark_bolt", None),
                    ]),
                ],
                4,
            ),
            book(
                "Geoclast",
                [
                    spell(&[("heavy_payload", None), ("lobbed_bomb", None)]),
                    spell(&[("spark_bolt", None)]),
                    spell(&[("lobbed_bomb", None)]),
                    spell(&[("bouncy", None), ("spark_bolt", None)]),
                ],
                2,
            ),
            book(
                "Jinx",
                [
                    spell(&[("alchemical_flask", Some(id("HexOoze")))]),
                    spell(&[("spark_bolt", None)]),
                    spell(&[("bouncy", None), ("lobbed_bomb", None)]),
                    spell(&[("arc_lightning", None)]),
                ],
                3,
            ),
            book(
                "Glacier",
                [
                    spell(&[("alchemical_flask", water)]),
                    spell(&[("spark_bolt", None)]),
                    spell(&[("lobbed_bomb", None)]),
                    spell(&[("bouncy", None), ("bouncy", None), ("spark_bolt", None)]),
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
            "Acid Catacombs",
            "Crystal Conduit",
            "Powder Mill",
            "Skyforge Aqueducts",
            "The Belltower Foundry",
            "Mossfall Vale",
            "Helix Laboratory",
            "Cinder Rail",
            "Sunken Orchard",
        ]
        .iter()
        .enumerate()
        .map(|(i, n)| {
            // Spawn counts follow the shipped maps (four on the two small classics, six
            // elsewhere), so lobby capacity behaves the same in headless walks.
            let xs: &[u16] = if matches!(*n, "Drowned Apothecary" | "Gallows Bridges") {
                &[96, 192, 320, 416]
            } else {
                &[48, 136, 216, 296, 376, 464]
            };
            let mut doc = LevelDoc::starter_with_spawns(stone, i as u8, xs);
            doc.name = (*n).to_owned();
            (doc.name.clone(), doc)
        })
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
            spell_names: Vec::new(),
            former_names: Vec::new(),
        }
    }
}
