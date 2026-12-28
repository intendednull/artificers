//! Editor documents (level blueprint, skin), persisted settings, their validators and share
//! codes.
//!
//! The level byte format is interim. Skins use the shared Format 2 codec.
//! Level documents use postcard via `proto::encode`, run-length encoded cells,
//! and share codes as `<prefix>.<hex>`.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sim::{MatId, Spellbook};

/// Canonical level size (tech §3.6).
pub const LEVEL_W: u16 = 512;
pub const LEVEL_H: u16 = 288;
/// Spawn pedestal headroom (CD §4.2): a `16×22` box above the pedestal must be clear.
pub const SPAWN_CLEAR_W: u16 = 16;
pub const SPAWN_CLEAR_H: u16 = 22;

/// Background themes for `select.canvas.theme`.
pub const THEMES: &[&str] = &[
    "Drowned Apothecary",
    "Copper Foundry",
    "Obsidian Reliquary",
    "Gallows Bridges",
    "Frozen Caldera",
    "Gaslamp Spires",
];
pub const GRAVITIES: &[&str] = &["Normal (1.0×)", "Low-G (0.65×)", "Heavy (1.35×)"];
pub const WINDS: &[&str] = &["Calm", "Gusty", "Gale"];

/// A level blueprint being edited in World Canvas. Cells are shared copy-on-write so cloning
/// the model (walkers, undo history) is cheap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelDoc {
    pub name: String,
    pub w: u16,
    pub h: u16,
    /// Row-major material ids.
    pub cells: Arc<Vec<u8>>,
    /// Pedestals `(x, y)`: the cell the artificer stands on top of is `(x, y + 1)`.
    pub spawns: Vec<(u16, u16)>,
    pub theme: u8,
    pub gravity: u8,
    pub wind: u8,
}

/// Identity of a copy-on-write blueprint for view caches. Keeping a
/// weak reference prevents allocator address reuse without holding the
/// cells alive. `Arc::make_mut` detaches the old identity before writing
/// even when there is only one strong owner. Metadata and spawn order
/// are compared exactly, without a grid scan or a lossy sum of positions.
#[derive(Clone, Debug)]
pub struct LevelRevision {
    cells: std::sync::Weak<Vec<u8>>,
    size: (u16, u16),
    spawns: Vec<(u16, u16)>,
    name: String,
    meta: (u8, u8, u8),
}

impl LevelRevision {
    pub fn matches(&self, doc: &LevelDoc) -> bool {
        self.cells.as_ptr() == Arc::as_ptr(&doc.cells)
            && self.size == (doc.w, doc.h)
            && self.spawns == doc.spawns
            && self.name == doc.name
            && self.meta == (doc.theme, doc.gravity, doc.wind)
    }
}

/// One failed level-validator rule. `rule` is the `err.canvas.<rule>` slot name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleFailure {
    pub rule: &'static str,
    pub message: String,
}

/// The title field and imported drafts follow the same character rules.
pub(crate) fn map_title(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .take(content::level::TITLE_MAX)
        .collect()
}

impl LevelDoc {
    pub fn revision(&self) -> LevelRevision {
        LevelRevision {
            cells: Arc::downgrade(&self.cells),
            size: (self.w, self.h),
            spawns: self.spawns.clone(),
            name: self.name.clone(),
            meta: (self.theme, self.gravity, self.wind),
        }
    }

    /// An empty (all-Air) canvas.
    pub fn empty() -> LevelDoc {
        LevelDoc {
            name: "Untitled Map".into(),
            w: LEVEL_W,
            h: LEVEL_H,
            cells: Arc::new(vec![0; usize::from(LEVEL_W) * usize::from(LEVEL_H)]),
            spawns: Vec::new(),
            theme: 0,
            gravity: 0,
            wind: 1,
        }
    }

    /// A simple valid starter arena: rolling stone ground and two pedestals. `variant` shifts
    /// the terrain so arenas differ.
    pub fn starter(stone: MatId, variant: u8) -> LevelDoc {
        LevelDoc::starter_with_spawns(stone, variant, &[96, 416])
    }

    /// [`LevelDoc::starter`] with a pedestal at each of `spawn_xs`.
    pub(crate) fn starter_with_spawns(stone: MatId, variant: u8, spawn_xs: &[u16]) -> LevelDoc {
        let mut d = LevelDoc::empty();
        d.name = THEMES
            .get(usize::from(variant))
            .copied()
            .unwrap_or("Arena")
            .into();
        d.theme = variant % THEMES.len() as u8;
        let cells = Arc::make_mut(&mut d.cells);
        for x in 0..d.w {
            // Ground top between rows 200 and 232, a gentle wave.
            let wave = i32::from((x / 8 + u16::from(variant) * 7) % 32);
            let top = 200 + if wave < 16 { wave } else { 32 - wave };
            for y in top as u16..d.h {
                cells[usize::from(y) * usize::from(d.w) + usize::from(x)] = stone.0;
            }
        }
        let top_at = |d: &LevelDoc, x: u16| (0..d.h).find(|&y| d.get(x, y) != 0).unwrap_or(d.h);
        for &sx in spawn_xs {
            // Stand on the highest ground under the 16 px headroom box, with an 8 px stone
            // pedestal column so the full footing width (`content::level::FOOTING_W`) is solid.
            let top = (sx - SPAWN_CLEAR_W / 2..sx + SPAWN_CLEAR_W / 2)
                .map(|x| top_at(&d, x))
                .min()
                .unwrap_or(d.h);
            for fx in sx.saturating_sub(4)..(sx + 4).min(d.w) {
                for y in top..top_at(&d, fx) {
                    d.set(fx, y, stone.0);
                }
            }
            d.spawns.push((sx, top.saturating_sub(1)));
        }
        d
    }

    /// Gravity preset selected in World Canvas (`select.canvas.gravity`).
    pub fn gravity_preset(&self) -> sim::GravityPreset {
        match self.gravity {
            1 => sim::GravityPreset::Low,
            2 => sim::GravityPreset::Heavy,
            _ => sim::GravityPreset::Normal,
        }
    }

    /// Wind preset selected in World Canvas (`select.canvas.wind`).
    pub fn wind_preset(&self) -> sim::WindPreset {
        match self.wind {
            0 => sim::WindPreset::Calm,
            2 => sim::WindPreset::Gale,
            _ => sim::WindPreset::Gusty,
        }
    }

    /// Converts this blueprint into the canonical [`content::LevelData`] used on the wire and by
    /// `content::resolve` → `Sim::new`.
    pub fn to_level_data(&self) -> content::LevelData {
        use content::level::{
            LEVEL_FORMAT, LevelMeta, LevelTheme, SuddenDeathDefault, TITLE_MAX, WindProfile,
        };
        let trimmed = self.name.trim();
        let title: String = if trimmed.is_empty() {
            "Custom Map".into()
        } else {
            trimmed.chars().take(TITLE_MAX).collect()
        };
        let theme = match self.theme {
            1 => LevelTheme::CopperFoundry,
            2 => LevelTheme::ObsidianReliquary,
            3 => LevelTheme::GallowsBridges,
            4 => LevelTheme::FrozenCaldera,
            5 => LevelTheme::GaslampSpires,
            _ => LevelTheme::DrownedApothecary,
        };
        let gravity_pct = self.gravity_preset().pct();
        let wind_profile = match self.wind {
            0 => WindProfile::Calm,
            2 => WindProfile::Gale,
            _ => WindProfile::Gusty,
        };
        content::LevelData {
            meta: LevelMeta {
                format: LEVEL_FORMAT,
                title,
                author: String::new(),
                theme,
                gravity_pct,
                wind_profile,
                sudden_death: SuddenDeathDefault::LavaTide,
                spawns: self.spawns.iter().map(|&(x, y)| [x, y]).collect(),
            },
            w: self.w,
            h: self.h,
            cells: self.cells.iter().copied().map(MatId).collect(),
        }
    }

    /// Converts a canonical [`content::LevelData`] (starter arena or imported `arl1.` level) into
    /// a [`LevelDoc`], preserving terrain, spawns, theme, gravity and wind.
    pub fn from_level_data(l: &content::LevelData) -> LevelDoc {
        use content::level::{LevelTheme, WindProfile};
        let theme = match l.meta.theme {
            LevelTheme::DrownedApothecary => 0,
            LevelTheme::CopperFoundry => 1,
            LevelTheme::ObsidianReliquary => 2,
            LevelTheme::GallowsBridges => 3,
            LevelTheme::FrozenCaldera => 4,
            LevelTheme::GaslampSpires => 5,
        };
        let gravity = match l.meta.gravity_pct {
            65 => 1,
            135 => 2,
            _ => 0,
        };
        let wind = match l.meta.wind_profile {
            WindProfile::Calm => 0,
            WindProfile::Gusty => 1,
            WindProfile::Gale => 2,
        };
        LevelDoc {
            name: l.meta.title.clone(),
            w: l.w,
            h: l.h,
            cells: Arc::new(l.cells.iter().map(|m| m.0).collect()),
            spawns: l.meta.spawns.iter().map(|&[x, y]| (x, y)).collect(),
            theme,
            gravity,
            wind,
        }
    }

    /// Canonical `LevelBlob` bytes suitable for `Session::set_level` / `content::resolve`.
    pub fn to_level_blob(&self) -> Option<Vec<u8>> {
        self.to_level_data().to_blob().ok()
    }

    pub fn get(&self, x: u16, y: u16) -> u8 {
        if x < self.w && y < self.h {
            self.cells[usize::from(y) * usize::from(self.w) + usize::from(x)]
        } else {
            0
        }
    }

    /// Sets a cell; returns whether it changed. Out-of-bounds writes are ignored.
    pub fn set(&mut self, x: u16, y: u16, v: u8) -> bool {
        if x >= self.w || y >= self.h {
            return false;
        }
        let i = usize::from(y) * usize::from(self.w) + usize::from(x);
        if self.cells[i] == v {
            return false;
        }
        Arc::make_mut(&mut self.cells)[i] = v;
        true
    }

    /// Non-Air cells as a percentage of all cells.
    pub fn density_pct(&self) -> u32 {
        let total = self.cells.len().max(1) as u64;
        let filled = self.cells.iter().filter(|&&c| c != 0).count() as u64;
        (filled * 100 / total) as u32
    }

    /// Solid + powder cells as a percentage of all cells (matches `content::LevelData::validate`).
    pub fn density_pct_tables(&self, tables: &sim::Tables) -> u32 {
        let total = self.cells.len().max(1) as u64;
        let dense = self
            .cells
            .iter()
            .filter(|&&c| {
                tables
                    .mat(MatId(c))
                    .is_some_and(|p| matches!(p.phase, sim::Phase::Solid | sim::Phase::Powder))
            })
            .count() as u64;
        (dense * 100 / total) as u32
    }

    /// Whether cell `(x, y)` is safe solid/powder footing (not Air, Liquid, Gas, Hazard or Explosive).
    pub fn is_safe_footing_cell(&self, x: u16, y: u16, tables: &sim::Tables) -> bool {
        if x >= self.w || y >= self.h {
            return false;
        }
        let m = MatId(self.get(x, y));
        tables.mat(m).is_some_and(|p| {
            matches!(p.phase, sim::Phase::Solid | sim::Phase::Powder)
                && !p
                    .tags
                    .intersects(sim::tables::MatTags::HAZARD | sim::tables::MatTags::EXPLOSIVE)
        })
    }

    /// Whether `(x, y)` has the full 8 px safe footing strip at row `y + 1` (`content::level::FOOTING_W`).
    pub fn has_safe_footing(&self, x: u16, y: u16, tables: &sim::Tables) -> bool {
        let fy = i32::from(y) + 1;
        let half = i32::from(content::level::FOOTING_W / 2);
        let xi = i32::from(x);
        if fy >= i32::from(self.h) || xi - half < 0 || xi + half > i32::from(self.w) {
            return false;
        }
        (xi - half..xi + half).all(|cx| self.is_safe_footing_cell(cx as u16, fy as u16, tables))
    }

    /// Whether `(x, y)` has the full 16×22 Air headroom box inside the grid (`content::level::CLEAR_W/H`).
    pub fn has_clear_headroom(&self, x: u16, y: u16) -> bool {
        let half = i32::from(SPAWN_CLEAR_W / 2);
        let xi = i32::from(x);
        let yi = i32::from(y);
        let x0 = xi - half;
        let x1 = xi + half - 1;
        let y0 = yi - i32::from(SPAWN_CLEAR_H) + 1;
        if x0 < 0 || x1 >= i32::from(self.w) || y0 < 0 || yi >= i32::from(self.h) {
            return false;
        }
        (y0..=yi).all(|cy| (x0..=x1).all(|cx| self.get(cx as u16, cy as u16) == 0))
    }

    /// Canonical level validator (CD §4.2, identical to `content::LevelData::validate` /
    /// `content::resolve`). Ensures any map that passes World Canvas Save also loads in `Sim`.
    pub fn validate_tables(&self, tables: &sim::Tables) -> Vec<RuleFailure> {
        use content::level::LevelRule;
        let report = self.to_level_data().validate(tables);
        let mut out = Vec::new();
        if report.failures.iter().any(|f| f.rule == LevelRule::Spawns) {
            out.push(RuleFailure {
                rule: "spawns",
                message: format!("Needs 2–6 spawn pedestals (has {})", self.spawns.len()),
            });
        }
        let crowded: Vec<String> = report
            .failures
            .iter()
            .filter(|f| f.rule == LevelRule::SpawnClearance)
            .filter_map(|f| f.spawn.map(|i| format!("#{}", usize::from(i) + 1)))
            .collect();
        if !crowded.is_empty() {
            out.push(RuleFailure {
                rule: "spawn_clearance",
                message: format!(
                    "Spawn {} lacks {SPAWN_CLEAR_W}×{SPAWN_CLEAR_H} headroom",
                    spawn_list(&crowded)
                ),
            });
        }
        let unsafe_: Vec<String> = report
            .failures
            .iter()
            .filter(|f| f.rule == LevelRule::SafeFooting)
            .filter_map(|f| f.spawn.map(|i| format!("#{}", usize::from(i) + 1)))
            .collect();
        if !unsafe_.is_empty() {
            out.push(RuleFailure {
                rule: "safe_footing",
                message: format!(
                    "Spawn {} has no safe footing (needs 8 px solid/powder below, no Lava/Acid/Gunpowder)",
                    spawn_list(&unsafe_)
                ),
            });
        }
        if report
            .failures
            .iter()
            .any(|f| f.rule == LevelRule::TerrainDensity)
        {
            let d = if report.area == 0 {
                0
            } else {
                (u64::from(report.dense_cells) * 100 / u64::from(report.area)) as u32
            };
            out.push(RuleFailure {
                rule: "terrain_density",
                message: format!("Terrain density {d}% is outside 12–72%"),
            });
        }
        out
    }

    /// The level validator (UA §3.6 `badge.canvas.validator`, CD §4.2).
    pub fn validate(&self, hazards: &[MatId]) -> Vec<RuleFailure> {
        let mut out = Vec::new();
        let n = self.spawns.len();
        if !(2..=6).contains(&n) {
            out.push(RuleFailure {
                rule: "spawns",
                message: format!("Needs 2–6 spawn pedestals (has {n})"),
            });
        }
        let crowded: Vec<String> = self
            .spawns
            .iter()
            .enumerate()
            .filter(|&(_, &(x, y))| !self.clear_above(x, y))
            .map(|(i, _)| format!("#{}", i + 1))
            .collect();
        if !crowded.is_empty() {
            out.push(RuleFailure {
                rule: "spawn_clearance",
                message: format!(
                    "Spawn {} lacks {SPAWN_CLEAR_W}×{SPAWN_CLEAR_H} headroom",
                    spawn_list(&crowded)
                ),
            });
        }
        let unsafe_: Vec<String> = self
            .spawns
            .iter()
            .enumerate()
            .filter(|&(_, &(x, y))| {
                let below = self.get(x, y.saturating_add(1));
                below == 0 || hazards.iter().any(|h| h.0 == below)
            })
            .map(|(i, _)| format!("#{}", i + 1))
            .collect();
        if !unsafe_.is_empty() {
            out.push(RuleFailure {
                rule: "safe_footing",
                message: format!(
                    "Spawn {} has no safe footing (Air, Lava or Acid below)",
                    spawn_list(&unsafe_)
                ),
            });
        }
        let d = self.density_pct();
        if !(12..=72).contains(&d) {
            out.push(RuleFailure {
                rule: "terrain_density",
                message: format!("Terrain density {d}% is outside 12–72%"),
            });
        }
        out
    }

    fn clear_above(&self, x: u16, y: u16) -> bool {
        let x0 = x.saturating_sub(SPAWN_CLEAR_W / 2);
        let y0 = (y + 1).saturating_sub(SPAWN_CLEAR_H);
        if x0 + SPAWN_CLEAR_W > self.w || y + 1 < SPAWN_CLEAR_H {
            return false;
        }
        (y0..=y).all(|yy| (x0..x0 + SPAWN_CLEAR_W).all(|xx| self.get(xx, yy) == 0))
    }

    /// Shape and palette checks common to playable maps and drafts.
    /// The separate play rules still allow an artist to import a draft
    /// without working spawns and repair it in the editor.
    pub(crate) fn editable(&self, tables: &sim::Tables) -> bool {
        content::validate_map_dimensions(self.w, self.h).is_ok()
            && self.cells.len() == usize::from(self.w) * usize::from(self.h)
            && content::profile::valid_item_name(&self.name)
            && self.spawns.len() <= content::level::SPAWNS_MAX
            && self.spawns.iter().all(|&(x, y)| x < self.w && y < self.h)
            && self.cells.iter().all(|&m| tables.mat(MatId(m)).is_some())
    }

    /// Earlier builds exported bsl1. Read those maps here only.
    /// The canonical level decoder and the network protocol stay strict.
    pub(crate) fn from_map_code(text: &str, tables: &sim::Tables) -> Option<Self> {
        if text.len() > MAX_LEVEL_CODE_BYTES {
            return None;
        }
        let mut doc = match content::LevelData::from_share_code(text) {
            Ok(level) => Self::from_level_data(&level),
            Err(content::LevelCodecError::OldCode) => {
                let bytes = content::pixel::decode_hex_share_code(
                    LEGACY_LEVEL_CODE,
                    text,
                    LEGACY_LEVEL_BYTES,
                )
                .ok()?;
                Self::from_bytes(&bytes)?
            }
            Err(_) => return None,
        };
        doc.name = map_title(&doc.name);
        if doc.name.trim().is_empty() {
            doc.name = "Untitled Map".into();
        }
        doc.editable(tables).then_some(doc)
    }

    /// Local editor representation. Profile items, room maps and new
    /// exports go through the canonical LevelData codec.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut runs: Vec<(u8, u32)> = Vec::new();
        for &c in self.cells.iter() {
            match runs.last_mut() {
                Some((v, n)) if *v == c => *n += 1,
                _ => runs.push((c, 1)),
            }
        }
        proto::encode(&LevelWire {
            name: self.name.clone(),
            w: self.w,
            h: self.h,
            runs,
            spawns: self.spawns.clone(),
            meta: [self.theme, self.gravity, self.wind],
        })
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<LevelDoc> {
        if bytes.len() > LEGACY_LEVEL_BYTES {
            return None;
        }
        let wire: LevelWire = proto::decode(bytes).ok()?;
        if wire.w == 0 || wire.h == 0 || wire.w > 1024 || wire.h > 576 || wire.spawns.len() > 6 {
            return None;
        }
        let total = usize::from(wire.w) * usize::from(wire.h);
        let mut cells = Vec::with_capacity(total);
        let mut previous = None;
        for (v, n) in wire.runs {
            let n = usize::try_from(n).ok()?;
            if n == 0 || n > total - cells.len() || previous.replace(v) == Some(v) {
                return None;
            }
            cells.extend(std::iter::repeat_n(v, n));
        }
        if cells.len() != total
            || usize::from(wire.meta[0]) >= THEMES.len()
            || usize::from(wire.meta[1]) >= GRAVITIES.len()
            || usize::from(wire.meta[2]) >= WINDS.len()
        {
            return None;
        }
        Some(LevelDoc {
            name: wire.name,
            w: wire.w,
            h: wire.h,
            cells: Arc::new(cells),
            spawns: wire.spawns,
            theme: wire.meta[0],
            gravity: wire.meta[1],
            wind: wire.meta[2],
        })
    }
}

#[derive(Serialize, Deserialize)]
struct LevelWire {
    name: String,
    w: u16,
    h: u16,
    runs: Vec<(u8, u32)>,
    spawns: Vec<(u16, u16)>,
    meta: [u8; 3],
}

// ---------------------------------------------------------------------------------------------
// Skins

mod outfits;

/// Wardrobe layer names, in tab order (`tab.wardrobe.slot.<name>`).
pub const SKIN_LAYERS: &[&str] = &["hat", "robe", "focus", "tombstone"];
/// Layer sizes `(w, h)` (UA §3.7).
pub const SKIN_SIZES: [(u16, u16); 4] = [(16, 10), (12, 12), (10, 4), (12, 14)];
/// Preset slot names (`list.wardrobe.preset.<name>`).
pub const SKIN_PRESETS: &[&str] = &[
    "lamplighter",
    "plague_alchemist",
    "cinder_friar",
    "wax_seal_medium",
];
/// Display names for [`SKIN_PRESETS`] (Runic Artifice pass; slot ids stay stable).
pub const SKIN_PRESET_LABELS: &[&str] = &["Wayfarer", "Scribe", "Forger", "Seer"];
/// Curated palette size; pixel values are `0` transparent, `1..=24` palette, `25..=31` custom RGB.
pub const PALETTE_LEN: u8 = 24;
pub const CUSTOM_COLOUR: u8 = content::CUSTOM_SLOT_START;
/// Maximum epitaph length in chars.
pub const EPITAPH_MAX: usize = 32;
/// Minimum core coverage, measured on the same composite as the match.
pub const CORE_FILL_PCT: u32 = 40;

/// An Artificer skin being edited in Pixel Wardrobe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkinDoc {
    /// One pixel grid per [`SKIN_LAYERS`] entry, row-major, sized by [`SKIN_SIZES`].
    pub layers: [Vec<u8>; 4],
    /// The seven opaque RGB inks used by the room and the share codec.
    pub custom: content::CustomPalette,
    pub epitaph: String,
}

impl SkinDoc {
    /// A deterministic preset look.
    pub fn preset(i: u8) -> SkinDoc {
        SkinDoc {
            layers: outfits::layers(i),
            custom: [[0; 3]; content::CUSTOM_SLOTS],
            epitaph: String::new(),
        }
    }

    pub fn opaque(&self, index: u8) -> bool {
        (1..=content::MAX_PIXEL_INDEX).contains(&index)
    }

    pub fn used_inks(&self) -> [bool; content::CUSTOM_SLOTS] {
        let mut used = [false; content::CUSTOM_SLOTS];
        for &p in self.layers.iter().flatten() {
            if let Some(slot) = p
                .checked_sub(CUSTOM_COLOUR)
                .and_then(|i| used.get_mut(usize::from(i)))
            {
                *slot = true;
            }
        }
        used
    }

    fn artwork(&self) -> Option<content::Skin> {
        content::Skin::from_layers(
            self.layers.clone(),
            self.custom,
            content::skin::sanitize_epitaph(&self.epitaph),
        )
        .ok()
    }

    /// Canonical artwork used for the match. Local copies keep the epitaph.
    /// The network sender removes it before creating a room blob.
    pub fn match_skin(&self) -> Option<content::Skin> {
        let skin = self.artwork()?;
        skin.validate().ok()?;
        Some(skin)
    }

    /// Opaque cells in the 8×12 core of the assembled, resting pose.
    pub fn core_pixels(&self) -> u8 {
        self.artwork().map_or(0, |s| s.core_opaque())
    }

    /// Empty pixels on this layer where one stroke can increase coverage.
    /// Test against the resting composite so a covered pixel never gets a dot.
    pub fn repair_cells(&self, layer: usize) -> Vec<usize> {
        let (ox, oy) = match layer {
            0 => (0, 0),
            1 => (2, 8),
            _ => return Vec::new(),
        };
        let Some(skin) = self.artwork().filter(|s| s.validate().is_err()) else {
            return Vec::new();
        };
        let (x0, y0, w, h) = content::skin::CORE;
        let (lw, lh) = SKIN_SIZES[layer];
        let mut cells = Vec::new();
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                if x >= ox
                    && y >= oy
                    && u16::from(x - ox) < lw
                    && u16::from(y - oy) < lh
                    && !skin.composite_opaque(x, y)
                {
                    cells.push(usize::from(y - oy) * usize::from(lw) + usize::from(x - ox));
                }
            }
        }
        cells
    }

    pub fn core_fill_pct(&self) -> u32 {
        let (_, _, w, h) = content::skin::CORE;
        u32::from(self.core_pixels()) * 100 / (u32::from(w) * u32::from(h))
    }

    pub fn is_valid(&self) -> bool {
        self.match_skin().is_some()
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.artwork()
            .and_then(|s| s.to_canonical().ok())
            .unwrap_or_default()
    }

    fn from_artwork(art: content::Skin) -> Self {
        Self {
            layers: [art.hat, art.robe, art.focus, art.tombstone],
            custom: art.custom,
            epitaph: art.epitaph,
        }
    }

    /// Legacy documents started with the length of the 160-pixel hat, never
    /// the current format byte. Only the old format has a single RGBA swatch.
    fn from_legacy(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > content::skin::SKIN_BLOB_MAX {
            return None;
        }
        let (mut layers, [r, g, b, a], epitaph): ([Vec<u8>; 4], [u8; 4], String) =
            proto::decode(bytes).ok()?;
        if epitaph.chars().count() > EPITAPH_MAX
            || layers.iter().flatten().any(|&i| i > CUSTOM_COLOUR)
        {
            return None;
        }
        if a == 0 {
            for i in layers.iter_mut().flatten() {
                if *i == CUSTOM_COLOUR {
                    *i = 0;
                }
            }
        }
        let mut custom = [[0; 3]; content::CUSTOM_SLOTS];
        if a > 0 {
            custom[0] = [r, g, b];
        }
        content::Skin::from_layers(layers, custom, content::skin::sanitize_epitaph(&epitaph))
            .ok()
            .map(Self::from_artwork)
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.first().copied() == Some(content::skin::SKIN_FORMAT) {
            content::Skin::from_canonical(bytes)
                .ok()
                .map(Self::from_artwork)
        } else {
            Self::from_legacy(bytes)
        }
    }

    pub fn from_code(text: &str) -> Option<Self> {
        if text.len() > content::skin::SKIN_CODE_MAX {
            return None;
        }
        if let Ok(skin) = content::Skin::from_share_code(text) {
            return Some(Self::from_artwork(skin));
        }
        let legacy = parse_share_code("bss1", text)?;
        Self::from_legacy(&legacy)
    }

    /// Use the match codec's row-major, most-significant-bit-first convention.
    pub fn tombstone_mask(&self) -> sim::TombstoneMask {
        self.artwork()
            .map_or(sim::TombstoneMask::SOLID, |skin| skin.tombstone_mask())
    }
}

// ---------------------------------------------------------------------------------------------
// Assembled-Artificer preview (`canvas.wardrobe.preview`, UA §3.7 "Live animated preview")

/// Preview scene size in pixels: the whole Artificer (hat over robe, Focus in hand) standing on a
/// 4-row strip of ground, with headroom for the cast spark.
pub const PREVIEW_W: u16 = 32;
pub const PREVIEW_H: u16 = 32;
/// First ground row of the preview scene (rows `PREVIEW_GROUND..PREVIEW_H`).
pub const PREVIEW_GROUND: u16 = 28;
/// Preview pixel value for the cast spark's hot core (not a palette index).
pub const PREVIEW_SPARK_CORE: u8 = 255;
/// Preview pixel value for the cast spark's glow.
pub const PREVIEW_SPARK_GLOW: u8 = 254;

/// One frame of the preview loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewFrame {
    /// Rest pose.
    Idle0,
    /// Breath: hat and Focus 1 px lower.
    Idle1,
    /// Cast: Focus raised and thrust forward, hat trails, a spark at the tip.
    Cast,
}

impl PreviewFrame {
    pub const ALL: [PreviewFrame; 3] =
        [PreviewFrame::Idle0, PreviewFrame::Idle1, PreviewFrame::Cast];
}

/// Top-left of the 16×20 Artificer composite inside the preview scene: feet on the ground.
pub const PREVIEW_ORIGIN: (i32, i32) = (6, PREVIEW_GROUND as i32 - 20);

impl SkinDoc {
    /// The assembled Artificer as one `PREVIEW_W × PREVIEW_H` row-major frame, facing right
    /// unless `facing_left`. Values: `0` empty (scene background shows), `1..=25` skin pixels as
    /// in the layers, [`PREVIEW_SPARK_CORE`] / [`PREVIEW_SPARK_GLOW`] for the cast spark.
    ///
    /// Composite as `content::skin` defines it (16×20 canvas: robe at `(2,8)`, hat at `(0,0)`
    /// drawn over it), plus the Focus held in front of the body at the right hand. The tombstone
    /// is not part of the standing Artificer.
    pub fn preview_frame(&self, frame: PreviewFrame, facing_left: bool) -> Vec<u8> {
        let (w, h) = (i32::from(PREVIEW_W), i32::from(PREVIEW_H));
        let mut out = vec![0u8; (w * h) as usize];
        let (ox, oy) = PREVIEW_ORIGIN;
        let mut put = |x: i32, y: i32, v: u8| {
            let x = if facing_left { w - 1 - x } else { x };
            if v != 0 && (0..w).contains(&x) && (0..h).contains(&y) {
                out[(y * w + x) as usize] = v;
            }
        };
        let blit = |layer: usize, at: (i32, i32), put: &mut dyn FnMut(i32, i32, u8)| {
            let (lw, lh) = SKIN_SIZES[layer];
            let (lw, lh) = (i32::from(lw), i32::from(lh));
            for (i, &v) in self.layers[layer]
                .iter()
                .enumerate()
                .take((lw * lh) as usize)
            {
                let i = i as i32;
                if self.opaque(v) {
                    put(ox + at.0 + i % lw, oy + at.1 + i / lw, v);
                }
            }
        };
        let (hat, focus) = match frame {
            PreviewFrame::Idle0 => ((0, 0), (11, 10)),
            PreviewFrame::Idle1 => ((0, 1), (11, 11)),
            PreviewFrame::Cast => ((-1, 0), (12, 8)),
        };
        blit(1, (2, 8), &mut put);
        blit(0, hat, &mut put);
        blit(2, focus, &mut put);
        if frame == PreviewFrame::Cast {
            let (sx, sy) = (ox + focus.0 + 11, oy + focus.1 + 1);
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                put(sx + dx, sy + dy, PREVIEW_SPARK_GLOW);
            }
            put(sx + 2, sy, PREVIEW_SPARK_GLOW);
            put(sx, sy, PREVIEW_SPARK_CORE);
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Settings

pub const SCALE_OPTIONS: &[&str] = &["Integer Crisp", "Smooth Fit"];
pub const COLORBLIND_OPTIONS: &[&str] = &["Default", "Deuteranopia", "Protanopia", "Tritanopia"];
pub const SHAKE_STEPS: &[u8] = &[0, 50, 100];

/// Device-local `localStorage` key for persisted audio mixer preferences (never synced in profiles).
pub const AUDIO_STORAGE_KEY: &str = "artificers.audio.v1";
/// Maximum accepted payload size for `artificers.audio.v1`.
pub const MAX_AUDIO_STORAGE_BYTES: usize = 2048;

/// Device-local `localStorage` key for persisted visuals & accessibility preferences.
pub const VISUALS_STORAGE_KEY: &str = "artificers.visuals.v1";
/// Maximum accepted payload size for `artificers.visuals.v1`.
pub const MAX_VISUALS_STORAGE_BYTES: usize = 2048;

/// Persisted settings (`modal.settings`). Volumes `0..=100`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub master: u8,
    pub music: u8,
    pub sfx: u8,
    pub ambience: u8,
    pub ui: u8,
    pub muted: bool,
    pub bloom: bool,
    pub rain: bool,
    /// Index into [`SHAKE_STEPS`].
    pub shake: u8,
    pub film_grain: bool,
    pub scale: u8,
    pub colorblind: u8,
    /// Outline width in px, 1 or 2.
    pub outline: u8,
    pub reduced_flash: bool,
    /// Live Trial: draw the player's own Artificer where its latest controls put it, without
    /// waiting for the room. Saved with the visuals only; the older binary record keeps its
    /// layout.
    #[serde(skip, default = "instant_movement_default")]
    pub instant_movement: bool,
}

fn instant_movement_default() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            master: 80,
            music: 80,
            sfx: 80,
            ambience: 60,
            ui: 80,
            muted: false,
            bloom: true,
            rain: true,
            shake: 2,
            film_grain: true,
            scale: 0,
            colorblind: 0,
            outline: 1,
            reduced_flash: false,
            instant_movement: instant_movement_default(),
        }
    }
}

impl Settings {
    pub fn to_bytes(&self) -> Vec<u8> {
        proto::encode(self)
    }

    pub fn from_bytes(b: &[u8]) -> Option<Settings> {
        let s: Settings = proto::decode(b).ok()?;
        let ok = s.master <= 100
            && s.music <= 100
            && s.sfx <= 100
            && s.ambience <= 100
            && s.ui <= 100
            && usize::from(s.shake) < SHAKE_STEPS.len()
            && usize::from(s.scale) < SCALE_OPTIONS.len()
            && usize::from(s.colorblind) < COLORBLIND_OPTIONS.len()
            && (1..=2).contains(&s.outline);
        ok.then_some(s)
    }

    /// Serializes the device-local audio settings to `artificers.audio.v1` JSON without requiring
    /// `serde_json` in `crates/ui`.
    pub fn audio_to_json(&self) -> String {
        format!(
            "{{\"version\":1,\"master\":{},\"music\":{},\"ambience\":{},\"sfx\":{},\"ui\":{},\"muted\":{}}}",
            self.master.min(100),
            self.music.min(100),
            self.ambience.min(100),
            self.sfx.min(100),
            self.ui.min(100),
            self.muted,
        )
    }

    /// Tolerantly applies a `artificers.audio.v1` JSON object onto this `Settings` struct.
    /// Clamps out-of-range volumes to `0..=100`, fills missing fields from [`Settings::default`],
    /// and ignores corrupt or oversized payloads cleanly.
    pub fn apply_audio_json(&mut self, raw: &str) -> bool {
        if raw.len() > MAX_AUDIO_STORAGE_BYTES {
            return false;
        }
        let Some(parsed) = parse_audio_prefs_json(raw) else {
            return false;
        };
        self.master = parsed.master.min(100);
        self.music = parsed.music.min(100);
        self.ambience = parsed.ambience.min(100);
        self.sfx = parsed.sfx.min(100);
        self.ui = parsed.ui.min(100);
        self.muted = parsed.muted;
        true
    }
    /// Normalized screen-shake scale (`0.0`, `0.5`, or `1.0`).
    pub fn shake_scale(&self) -> f32 {
        f32::from(*SHAKE_STEPS.get(usize::from(self.shake)).unwrap_or(&100)) / 100.0
    }

    /// True when Pixel Scale is set to `"Integer Crisp"` (`scale == 0`).
    pub fn int_scale(&self) -> bool {
        self.scale == 0
    }

    /// Serializes the device-local visuals & accessibility settings to `artificers.visuals.v1` JSON
    /// without requiring `serde_json` in `crates/ui`.
    pub fn visuals_to_json(&self) -> String {
        format!(
            "{{\"version\":1,\"bloom\":{},\"rain\":{},\"shake\":{},\"film_grain\":{},\"scale\":{},\"colorblind\":{},\"outline\":{},\"reduced_flash\":{},\"instant_movement\":{}}}",
            self.bloom,
            self.rain,
            usize::from(self.shake).min(SHAKE_STEPS.len() - 1),
            self.film_grain,
            usize::from(self.scale).min(SCALE_OPTIONS.len() - 1),
            usize::from(self.colorblind).min(COLORBLIND_OPTIONS.len() - 1),
            self.outline.clamp(1, 2),
            self.reduced_flash,
            self.instant_movement,
        )
    }

    /// Tolerantly applies a `artificers.visuals.v1` JSON object onto this `Settings` struct.
    /// Clamps out-of-range values, fills missing fields from [`Settings::default`], and ignores
    /// corrupt or oversized payloads cleanly.
    pub fn apply_visuals_json(&mut self, raw: &str) -> bool {
        if raw.len() > MAX_VISUALS_STORAGE_BYTES {
            return false;
        }
        let Some(parsed) = parse_visuals_prefs_json(raw) else {
            return false;
        };
        self.bloom = parsed.bloom;
        self.rain = parsed.rain;
        self.shake = parsed.shake;
        self.film_grain = parsed.film_grain;
        self.scale = parsed.scale;
        self.colorblind = parsed.colorblind;
        self.outline = parsed.outline;
        self.reduced_flash = parsed.reduced_flash;
        self.instant_movement = parsed.instant_movement;
        true
    }
}

struct ParsedVisualsPrefs {
    bloom: bool,
    rain: bool,
    shake: u8,
    film_grain: bool,
    scale: u8,
    colorblind: u8,
    outline: u8,
    reduced_flash: bool,
    instant_movement: bool,
}

struct ParsedAudioPrefs {
    master: u8,
    music: u8,
    ambience: u8,
    sfx: u8,
    ui: u8,
    muted: bool,
}

/// Minimal tolerant flat-object JSON parser for `artificers.audio.v1` (avoids `serde_json` dep in `ui`).
fn parse_audio_prefs_json(raw: &str) -> Option<ParsedAudioPrefs> {
    struct Json<'a>(&'a [u8]);
    impl<'a> Json<'a> {
        fn ws(&mut self) {
            while let Some(&b) = self.0.first() {
                if b.is_ascii_whitespace() {
                    self.0 = &self.0[1..];
                } else {
                    break;
                }
            }
        }
        fn eat(&mut self, ch: u8) -> bool {
            self.ws();
            if self.0.first() == Some(&ch) {
                self.0 = &self.0[1..];
                true
            } else {
                false
            }
        }
        fn str_tok(&mut self) -> Option<&'a str> {
            if !self.eat(b'"') {
                return None;
            }
            let start = self.0;
            let mut i = 0;
            while i < start.len() {
                match start[i] {
                    b'"' => {
                        let s = core::str::from_utf8(&start[..i]).ok()?;
                        self.0 = &start[i + 1..];
                        return Some(s);
                    }
                    b'\\' => i += 2,
                    _ => i += 1,
                }
            }
            None
        }
        fn u32_tok(&mut self) -> Option<u32> {
            self.ws();
            let mut n = 0usize;
            while n < self.0.len() && self.0[n].is_ascii_digit() {
                n += 1;
            }
            if n == 0 {
                return None;
            }
            let val = core::str::from_utf8(&self.0[..n])
                .ok()?
                .parse::<u32>()
                .ok()?;
            self.0 = &self.0[n..];
            Some(val)
        }
        fn bool_tok(&mut self) -> Option<bool> {
            self.ws();
            if self.0.starts_with(b"true") {
                self.0 = &self.0[4..];
                Some(true)
            } else if self.0.starts_with(b"false") {
                self.0 = &self.0[5..];
                Some(false)
            } else {
                None
            }
        }
        fn skip_value(&mut self) -> Option<()> {
            self.ws();
            match *self.0.first()? {
                b'"' => {
                    self.str_tok()?;
                    Some(())
                }
                b't' | b'f' => {
                    self.bool_tok()?;
                    Some(())
                }
                b'n' if self.0.starts_with(b"null") => {
                    self.0 = &self.0[4..];
                    Some(())
                }
                b'-' | b'0'..=b'9' => {
                    if self.0.first() == Some(&b'-') {
                        self.0 = &self.0[1..];
                    }
                    while let Some(&b) = self.0.first() {
                        if b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-') {
                            self.0 = &self.0[1..];
                        } else {
                            break;
                        }
                    }
                    Some(())
                }
                _ => None,
            }
        }
    }

    let d = Settings::default();
    let mut out = ParsedAudioPrefs {
        master: d.master,
        music: d.music,
        ambience: d.ambience,
        sfx: d.sfx,
        ui: d.ui,
        muted: d.muted,
    };
    let mut j = Json(raw.as_bytes());
    if !j.eat(b'{') {
        return None;
    }
    if !j.eat(b'}') {
        loop {
            let key = j.str_tok()?;
            if !j.eat(b':') {
                return None;
            }
            match key {
                "master" => out.master = j.u32_tok()?.min(100) as u8,
                "music" => out.music = j.u32_tok()?.min(100) as u8,
                "ambience" => out.ambience = j.u32_tok()?.min(100) as u8,
                "sfx" => out.sfx = j.u32_tok()?.min(100) as u8,
                "ui" => out.ui = j.u32_tok()?.min(100) as u8,
                "muted" => out.muted = j.bool_tok()?,
                _ => j.skip_value()?,
            }
            if j.eat(b',') {
                continue;
            }
            if j.eat(b'}') {
                break;
            }
            return None;
        }
    }
    j.ws();
    j.0.is_empty().then_some(out)
}

/// Minimal tolerant flat-object JSON parser for `artificers.visuals.v1` (avoids `serde_json` dep in `ui`).
fn parse_visuals_prefs_json(raw: &str) -> Option<ParsedVisualsPrefs> {
    struct Json<'a>(&'a [u8]);
    impl<'a> Json<'a> {
        fn ws(&mut self) {
            while let Some(&b) = self.0.first() {
                if b.is_ascii_whitespace() {
                    self.0 = &self.0[1..];
                } else {
                    break;
                }
            }
        }
        fn eat(&mut self, ch: u8) -> bool {
            self.ws();
            if self.0.first() == Some(&ch) {
                self.0 = &self.0[1..];
                true
            } else {
                false
            }
        }
        fn str_tok(&mut self) -> Option<&'a str> {
            if !self.eat(b'"') {
                return None;
            }
            let start = self.0;
            let mut i = 0;
            while i < start.len() {
                match start[i] {
                    b'"' => {
                        let s = core::str::from_utf8(&start[..i]).ok()?;
                        self.0 = &start[i + 1..];
                        return Some(s);
                    }
                    b'\\' => i += 2,
                    _ => i += 1,
                }
            }
            None
        }
        fn u32_tok(&mut self) -> Option<u32> {
            self.ws();
            let mut n = 0usize;
            while n < self.0.len() && self.0[n].is_ascii_digit() {
                n += 1;
            }
            if n == 0 {
                return None;
            }
            let val = core::str::from_utf8(&self.0[..n])
                .ok()?
                .parse::<u32>()
                .ok()?;
            self.0 = &self.0[n..];
            Some(val)
        }
        fn bool_tok(&mut self) -> Option<bool> {
            self.ws();
            if self.0.starts_with(b"true") {
                self.0 = &self.0[4..];
                Some(true)
            } else if self.0.starts_with(b"false") {
                self.0 = &self.0[5..];
                Some(false)
            } else {
                None
            }
        }
        fn skip_value(&mut self) -> Option<()> {
            self.ws();
            match *self.0.first()? {
                b'"' => {
                    self.str_tok()?;
                    Some(())
                }
                b't' | b'f' => {
                    self.bool_tok()?;
                    Some(())
                }
                b'n' if self.0.starts_with(b"null") => {
                    self.0 = &self.0[4..];
                    Some(())
                }
                b'-' | b'0'..=b'9' => {
                    if self.0.first() == Some(&b'-') {
                        self.0 = &self.0[1..];
                    }
                    while let Some(&b) = self.0.first() {
                        if b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-') {
                            self.0 = &self.0[1..];
                        } else {
                            break;
                        }
                    }
                    Some(())
                }
                _ => None,
            }
        }
    }

    let d = Settings::default();
    let mut out = ParsedVisualsPrefs {
        bloom: d.bloom,
        rain: d.rain,
        shake: d.shake,
        film_grain: d.film_grain,
        scale: d.scale,
        colorblind: d.colorblind,
        outline: d.outline,
        reduced_flash: d.reduced_flash,
        instant_movement: d.instant_movement,
    };
    let mut j = Json(raw.as_bytes());
    if !j.eat(b'{') {
        return None;
    }
    if !j.eat(b'}') {
        loop {
            let key = j.str_tok()?;
            if !j.eat(b':') {
                return None;
            }
            match key {
                "bloom" => out.bloom = j.bool_tok()?,
                "rain" => out.rain = j.bool_tok()?,
                "shake" => {
                    out.shake = j.u32_tok()?.min((SHAKE_STEPS.len() - 1) as u32) as u8;
                }
                "film_grain" => out.film_grain = j.bool_tok()?,
                "scale" => {
                    out.scale = j.u32_tok()?.min((SCALE_OPTIONS.len() - 1) as u32) as u8;
                }
                "colorblind" => {
                    out.colorblind = j.u32_tok()?.min((COLORBLIND_OPTIONS.len() - 1) as u32) as u8;
                }
                "outline" => out.outline = j.u32_tok()?.clamp(1, 2) as u8,
                "reduced_flash" => out.reduced_flash = j.bool_tok()?,
                "instant_movement" => out.instant_movement = j.bool_tok()?,
                _ => j.skip_value()?,
            }
            if j.eat(b',') {
                continue;
            }
            if j.eat(b'}') {
                break;
            }
            return None;
        }
    }
    j.ws();
    j.0.is_empty().then_some(out)
}

// ---------------------------------------------------------------------------------------------
// Share codes

/// Unpainted books with automatic labels keep their original four-field layout.
pub const BOOK_CODE: &str = "arb2";
/// Pre-5+2 (4-wand) spellbook code prefix, rejected with a dedicated `err.import.old_spellbook`.
pub const OLD_BOOK_CODE: &str = "bsb1";
pub const BOOK_FORMAT_VERSION: u8 = 2;
pub const LEVEL_CODE: &str = content::level::LEVEL_CODE_PREFIX;
pub(crate) const LEGACY_LEVEL_CODE: &str = "bsl1";
// All old exports were row-major RLE: two bytes per cell in the
// least-compressible case, plus the bounded name, pedestals and header.
const LEGACY_LEVEL_BYTES: usize =
    2 * content::LEVEL_MAX_W as usize * content::LEVEL_MAX_H as usize + 512;
pub(crate) const MAX_LEVEL_CODE_BYTES: usize = 3 * LEGACY_LEVEL_BYTES + 4096;
pub const SKIN_CODE: &str = content::skin::SKIN_CODE_PREFIX;

/// Reason a spellbook share code failed to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookCodeError {
    /// Legacy 4-wand `bsb1.` share code (`err.import.old_spellbook`).
    OldFormat,
    /// Malformed or unrecognized code (`err.import.invalid_spellbook`).
    Invalid,
    /// A good code, but the list of books has no room for it.
    Full,
}

/// `<prefix>.<lowercase hex>`.
pub fn share_code(prefix: &str, bytes: &[u8]) -> String {
    let mut s = String::with_capacity(prefix.len() + 1 + bytes.len() * 2);
    s.push_str(prefix);
    s.push('.');
    for b in bytes {
        s.push(char::from(b"0123456789abcdef"[usize::from(b >> 4)]));
        s.push(char::from(b"0123456789abcdef"[usize::from(b & 15)]));
    }
    s
}

/// Inverse of [`share_code`]; whitespace is ignored, hex is case-insensitive.
pub fn parse_share_code(prefix: &str, code: &str) -> Option<Vec<u8>> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let (p, hex) = code.split_once('.')?;
    if !p.eq_ignore_ascii_case(prefix) || hex.is_empty() || hex.len() % 2 != 0 {
        return None;
    }
    let nib = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    hex.as_bytes()
        .chunks(2)
        .map(|p| Some(nib(p[0])? << 4 | nib(p[1])?))
        .collect()
}

pub fn book_code(book: &Spellbook) -> String {
    content::spellbook_code(book)
}

pub fn parse_book_code_result(code: &str) -> Result<Spellbook, BookCodeError> {
    if code.len() > content::share::SPELLBOOK_CODE_MAX {
        return Err(BookCodeError::Invalid);
    }
    let trimmed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some((p, _)) = trimmed.split_once('.')
        && p.eq_ignore_ascii_case(OLD_BOOK_CODE)
    {
        return Err(BookCodeError::OldFormat);
    }
    content::share::parse_book_code(code).ok_or(BookCodeError::Invalid)
}

pub fn parse_book_code(code: &str) -> Option<Spellbook> {
    parse_book_code_result(code).ok()
}

/// A map can have more spawns than its message has room for.
fn spawn_list(spawns: &[String]) -> String {
    if spawns.len() <= 4 {
        return spawns.join(", ");
    }
    format!("{} · {} more", spawns[..3].join(", "), spawns.len() - 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(f: &[u8], x: u16, y: u16) -> u8 {
        f[usize::from(y) * usize::from(PREVIEW_W) + usize::from(x)]
    }

    /// A skin with one distinct colour per layer, so the preview shows which layer won a pixel.
    fn layered_skin() -> SkinDoc {
        let mut d = SkinDoc::preset(0);
        for (l, v) in [(0usize, 1u8), (1, 2), (2, 3), (3, 4)] {
            d.layers[l].iter_mut().for_each(|p| *p = v);
        }
        d
    }

    #[test]
    fn preview_assembles_hat_over_robe_with_focus_in_hand() {
        let d = layered_skin();
        let f = d.preview_frame(PreviewFrame::Idle0, false);
        assert_eq!(f.len(), usize::from(PREVIEW_W) * usize::from(PREVIEW_H));
        // Composite origin (6, 8): hat rows 8..18, robe rows 16..28 at x 8..20.
        assert_eq!(px(&f, 6, 8), 1, "hat top-left");
        assert_eq!(px(&f, 8, 16), 1, "hat drawn over robe where they overlap");
        assert_eq!(px(&f, 8, 18), 2, "robe below the hat");
        assert_eq!(
            px(&f, 19, 27),
            2,
            "robe bottom-right, feet on the ground row above"
        );
        assert_eq!(px(&f, 8, PREVIEW_GROUND), 0, "nothing under the feet");
        // Focus 10×4 at (17, 18), in front of the robe and reaching past it.
        assert_eq!(px(&f, 17, 18), 3);
        assert_eq!(px(&f, 26, 21), 3);
        // Tombstone colour never appears on the standing Artificer.
        assert!(!f.contains(&4));
        assert!(!f.contains(&PREVIEW_SPARK_CORE));
    }

    #[test]
    fn preview_shows_every_painted_layer_pixel_except_the_tombstone() {
        // Any opaque pixel in hat, robe or focus is visible somewhere in the frame.
        let d = layered_skin();
        let f = d.preview_frame(PreviewFrame::Idle0, false);
        for v in [1u8, 2, 3] {
            assert!(f.contains(&v), "layer colour {v} missing");
        }
        let mut blank = d.clone();
        blank.layers[0].iter_mut().for_each(|p| *p = 0);
        assert!(!blank.preview_frame(PreviewFrame::Idle0, false).contains(&1));
    }

    #[test]
    fn preview_frames_animate_and_facing_mirrors() {
        let d = layered_skin();
        let i0 = d.preview_frame(PreviewFrame::Idle0, false);
        let i1 = d.preview_frame(PreviewFrame::Idle1, false);
        let cast = d.preview_frame(PreviewFrame::Cast, false);
        assert_ne!(i0, i1);
        assert_ne!(i0, cast);
        assert!(cast.contains(&PREVIEW_SPARK_CORE) && cast.contains(&PREVIEW_SPARK_GLOW));
        // The spark sits past the Focus tip and stays inside the scene.
        assert_eq!(px(&cast, 29, 17), PREVIEW_SPARK_CORE);
        let left = d.preview_frame(PreviewFrame::Cast, true);
        for y in 0..PREVIEW_H {
            for x in 0..PREVIEW_W {
                assert_eq!(px(&left, x, y), px(&cast, PREVIEW_W - 1 - x, y));
            }
        }
    }

    #[test]
    fn every_bad_spawn_of_a_full_map_fits_its_message() {
        let catalog = crate::catalog::Catalog::stub();
        let mut doc = LevelDoc::empty();
        doc.spawns = (0..16).map(|i| (20 + i * 25, 40)).collect();
        let failures = doc.validate_tables(&catalog.tables);
        let footing = failures.iter().find(|f| f.rule == "safe_footing").unwrap();
        assert!(
            footing
                .message
                .starts_with("Spawn #1, #2, #3 · 13 more has no")
        );
        for f in &failures {
            let id = crate::ids::ERR_CANVAS_RULE.named(f.rule).unwrap();
            let most = crate::model::message_limit(id.as_str());
            assert!(f.message.chars().count() <= most, "{}", f.message);
        }
    }

    #[test]
    fn level_round_trips_and_starter_is_valid() {
        let stone = MatId(2);
        let d = LevelDoc::starter(stone, 3);
        assert_eq!(d.validate(&[]), vec![]);
        let back = LevelDoc::from_bytes(&d.to_bytes()).unwrap();
        assert_eq!(back, d);
        assert!(LevelDoc::from_bytes(&[1, 2, 3]).is_none());
    }

    #[test]
    fn level_doc_converts_to_canonical_level_blob_and_validates() {
        let cat = crate::catalog::Catalog::stub();
        let stone = cat.mat("Stone").unwrap();
        let mut d = LevelDoc::starter(stone, 2);
        d.name = "Volcano Pit".into();
        d.theme = 1; // Copper Foundry
        d.gravity = 1; // Low-G (65%)
        d.wind = 2; // Gale
        assert_eq!(d.validate_tables(&cat.tables), vec![]);
        let blob = d.to_level_blob().expect("canonical LevelBlob");
        let decoded = content::LevelData::from_blob(&blob).expect("decode blob");
        assert!(decoded.validate(&cat.tables).ok());
        assert_eq!(decoded.meta.title, "Volcano Pit");
        assert_eq!(decoded.meta.gravity_pct, 65);
        assert_eq!(decoded.meta.wind(), sim::WindPreset::Gale);
        let round = LevelDoc::from_level_data(&decoded);
        assert_eq!(round, d);
    }

    #[test]
    fn widest_legacy_map_and_current_code_have_the_same_editor_pixels() {
        let cat = crate::catalog::Catalog::stub();
        let mut map = LevelDoc::empty();
        (map.w, map.h) = content::MAP_SIZE_LARGE;
        map.name = "月".repeat(content::level::TITLE_MAX);
        map.cells = std::sync::Arc::new(
            (0..usize::from(map.w) * usize::from(map.h))
                .map(|i| (i % 2) as u8)
                .collect(),
        );
        map.spawns = (0..6).map(|i| (100 + i * 115, 130)).collect();
        let interim = map.to_bytes();
        assert!(interim.len() <= LEGACY_LEVEL_BYTES);
        for text in [
            share_code(LEGACY_LEVEL_CODE, &interim),
            map.to_level_data().to_share_code().unwrap(),
        ] {
            let read = LevelDoc::from_map_code(&text, &cat.tables).unwrap();
            assert_eq!(read.name, map.name);
            assert_eq!(read.cells, map.cells);
            assert_eq!(read.spawns, map.spawns);
        }
    }

    #[test]
    fn legacy_grid_decoder_rejects_inconsistent_runs_and_oversized_claims() {
        let cat = crate::catalog::Catalog::stub();
        let area = u32::from(LEVEL_H) * u32::from(LEVEL_W);
        for runs in [
            vec![(0, 0), (1, area)],
            vec![(0, 1), (0, area - 1)],
            vec![(0, 1), (1, u32::MAX)],
            vec![(0, area - 1)],
        ] {
            let wire = LevelWire {
                name: "Hill".into(),
                w: LEVEL_W,
                h: LEVEL_H,
                runs,
                spawns: Vec::new(),
                meta: [0, 0, 0],
            };
            let raw = proto::encode(&wire);
            assert!(LevelDoc::from_bytes(&raw).is_none());
            assert!(
                LevelDoc::from_map_code(&share_code(LEGACY_LEVEL_CODE, &raw), &cat.tables)
                    .is_none()
            );
        }
    }

    #[test]
    fn map_titles_follow_the_input_rule_on_both_import_paths() {
        let cat = crate::catalog::Catalog::stub();
        let mut map = LevelDoc::empty();
        map.name = "two\nlines".into();
        for text in [
            share_code(LEGACY_LEVEL_CODE, &map.to_bytes()),
            map.to_level_data().to_share_code().unwrap(),
        ] {
            assert_eq!(
                LevelDoc::from_map_code(&text, &cat.tables).unwrap().name,
                "twolines"
            );
        }
        map.name = "月".repeat(500);
        let text = share_code(LEGACY_LEVEL_CODE, &map.to_bytes());
        assert_eq!(
            LevelDoc::from_map_code(&text, &cat.tables).unwrap().name,
            "月".repeat(32)
        );
        map.name = "\t\n".into();
        let text = share_code(LEGACY_LEVEL_CODE, &map.to_bytes());
        assert_eq!(
            LevelDoc::from_map_code(&text, &cat.tables).unwrap().name,
            "Untitled Map"
        );
    }

    #[test]
    fn empty_level_fails_spawns_and_density() {
        let rules: Vec<_> = LevelDoc::empty()
            .validate(&[])
            .iter()
            .map(|f| f.rule)
            .collect();
        assert_eq!(rules, ["spawns", "terrain_density"]);
    }

    #[test]
    fn share_codes_round_trip_and_reject_junk() {
        let c = share_code("arb2", &[2, 0, 255, 16]);
        assert_eq!(c, "arb2.0200ff10");
        assert_eq!(
            parse_share_code("arb2", " ARB2.0200FF10 "),
            Some(vec![2, 0, 255, 16])
        );
        for bad in ["", "arb2.", "arb2.0", "bsl1.00", "arb2.zz", "nonsense"] {
            assert_eq!(parse_share_code("arb2", bad), None, "{bad}");
        }
    }

    #[test]
    fn book_code_uses_arb2_and_flags_old_bsb1() {
        let book = sim::Tables::minimal().default_spellbook;
        let code = book_code(&book);
        assert!(code.starts_with("arb2.02"), "{code}");
        assert_eq!(parse_book_code(&code), Some(book));
        assert_eq!(
            parse_book_code_result("bsb1.001122"),
            Err(BookCodeError::OldFormat)
        );
        assert_eq!(
            parse_book_code_result("arb2.01deadbeef"),
            Err(BookCodeError::Invalid)
        );
    }

    #[test]
    fn wardrobe_coverage_matches_the_room_for_every_core_count() {
        // Fill only a fringe that the old robe-area check counted. Keep the
        // Focus and gravestone opaque. Neither makes this invisible body legal.
        let mut d = layered_skin();
        d.layers[0].fill(0);
        for (i, p) in d.layers[1].iter_mut().enumerate() {
            if (2..10).contains(&(i % 12)) && i / 12 < 10 {
                *p = 0;
            }
        }
        assert!(d.layers[1].iter().filter(|&&p| p != 0).count() >= 58);
        assert_eq!(d.core_pixels(), 0);
        assert!(!d.is_valid());
        for n in 0..=96 {
            assert_eq!(usize::from(d.core_pixels()), n);
            let visible = n >= 39;
            assert_eq!(d.core_fill_pct(), n as u32 * 100 / 96);
            assert_eq!(d.is_valid(), visible);
            assert_eq!(d.match_skin().is_some(), visible);
            if n == 96 {
                break;
            }
            let (x, y) = (n % 8, n / 8);
            if y < 4 {
                d.layers[0][(y + 6) * 16 + x + 4] = 9;
                if y >= 2 {
                    // The same skin pixel under a hat cannot count twice.
                    d.layers[1][(y - 2) * 12 + x + 2] = 12;
                }
            } else {
                d.layers[1][(y - 2) * 12 + x + 2] = 12;
            }
        }
        d.layers[0].fill(0);
        d.layers[1].fill(0);
        for n in 0..39 {
            d.layers[1][n / 8 * 12 + n % 8 + 2] = 7;
        }
        assert!(
            d.is_valid(),
            "39 central pixels suffice even with a bare fringe"
        );
        d.layers[2][3] = content::MAX_PIXEL_INDEX + 1;
        assert!(d.match_skin().is_none());
    }

    #[test]
    fn wardrobe_guides_predict_every_edit_that_increases_visibility() {
        let mut d = SkinDoc::preset(1);
        d.layers[1].fill(0);
        assert!(!d.is_valid());
        for layer in 0..4 {
            let cells = d.repair_cells(layer);
            let count = d.core_pixels();
            for i in 0..d.layers[layer].len() {
                let before = std::mem::replace(&mut d.layers[layer][i], 7);
                assert_eq!(d.core_pixels() > count, cells.contains(&i), "{layer}/{i}");
                d.layers[layer][i] = before;
            }
        }
        let baseline = d.to_bytes();
        let total = usize::from(content::skin::CORE_MIN_OPAQUE - d.core_pixels());
        let candidates = d.repair_cells(1);
        assert_eq!(baseline, d.to_bytes());
        for &index in candidates.iter().take(total) {
            d.layers[1][index] = 7;
        }
        assert!(d.is_valid());
        assert!(d.repair_cells(0).is_empty() && d.repair_cells(1).is_empty());
    }

    #[test]
    fn wardrobe_custom_holes_show_the_robe_and_masks_use_wire_order() {
        let mut d = layered_skin();
        d.layers[0].fill(CUSTOM_COLOUR);
        d.layers[3].fill(0);
        d.layers[3][0] = 1;
        d.layers[3][7] = CUSTOM_COLOUR;
        d.layers[3][167] = 1;
        let old = |a: u8| proto::encode(&(&d.layers, [11u8, 42, 123, a], &d.epitaph));
        let old_opaque = old(1);
        let erased = old(0);
        let d = SkinDoc::from_bytes(&erased).unwrap();
        assert_eq!(d.core_pixels(), 80);
        let skin = d.match_skin().unwrap();
        assert_eq!(skin.hat, vec![0; 160]);
        assert_eq!(d.tombstone_mask(), skin.tombstone_mask());
        assert_eq!(d.tombstone_mask().0[0], 0x80);
        assert_eq!(d.tombstone_mask().0[20], 0x01);
        let sample = |d: &SkinDoc| px(&d.preview_frame(PreviewFrame::Idle0, false), 12, 16);
        assert_eq!(sample(&d), 2);
        let d = SkinDoc::from_code(&share_code("bss1", &old_opaque)).unwrap();
        assert_eq!(d.custom[0], [11, 42, 123]);
        assert_eq!(sample(&d), CUSTOM_COLOUR);
        assert_eq!(d.core_pixels(), 96);
        assert_eq!(d.tombstone_mask().0[0], 0x81);
    }

    #[test]
    fn skin_presets_are_valid_and_round_trip() {
        let mut silhouettes = std::collections::BTreeSet::new();
        let mut foci = std::collections::BTreeSet::new();
        for i in 0..4 {
            let s = SkinDoc::preset(i);
            assert!(s.is_valid());
            assert_eq!(s.tombstone_mask(), sim::TombstoneMask::SOLID);
            let body: Vec<_> = s.layers[..2].iter().flatten().map(|&p| p != 0).collect();
            assert!(
                silhouettes.insert(body),
                "each outfit needs its own silhouette"
            );
            assert!(foci.insert(s.layers[2].clone()));
            assert!(s.layers.iter().flatten().all(|p| *p <= PALETTE_LEN));
            let skin = s.match_skin().unwrap();
            let blob = skin.to_canonical().unwrap();
            assert_eq!(content::Skin::from_canonical(&blob).unwrap(), skin);
            assert_eq!(SkinDoc::from_bytes(&s.to_bytes()), Some(s));
        }
    }

    #[test]
    fn audio_prefs_json_round_trips_and_loads_tolerantly() {
        assert_eq!(AUDIO_STORAGE_KEY, "artificers.audio.v1");
        let s = Settings {
            master: 50,
            music: 60,
            ambience: 0,
            sfx: 70,
            ui: 40,
            muted: true,
            ..Settings::default()
        };
        let raw = s.audio_to_json();
        let mut loaded = Settings::default();
        assert!(loaded.apply_audio_json(&raw));
        assert_eq!(
            (
                loaded.master,
                loaded.music,
                loaded.ambience,
                loaded.sfx,
                loaded.ui,
                loaded.muted
            ),
            (50, 60, 0, 70, 40, true)
        );
        // Partial + out-of-range JSON clamps cleanly and fills missing fields from defaults.
        let mut partial = Settings::default();
        assert!(partial.apply_audio_json(r#"{"music":150,"ambience":0}"#));
        assert_eq!(partial.music, 100);
        assert_eq!(partial.ambience, 0);
        assert_eq!(partial.master, Settings::default().master);
        assert_eq!(partial.ui, Settings::default().ui);
        // Corrupt or oversized JSON is safely ignored.
        let before = partial.clone();
        assert!(!partial.apply_audio_json("not json"));
        assert!(!partial.apply_audio_json(&" ".repeat(MAX_AUDIO_STORAGE_BYTES + 1)));
        assert_eq!(partial, before);
    }

    #[test]
    fn visuals_prefs_json_round_trips_and_loads_tolerantly() {
        assert_eq!(VISUALS_STORAGE_KEY, "artificers.visuals.v1");
        let s = Settings {
            bloom: false,
            rain: false,
            shake: 0,
            film_grain: false,
            scale: 1,
            colorblind: 2,
            outline: 2,
            reduced_flash: true,
            instant_movement: false,
            ..Settings::default()
        };
        assert_eq!(s.shake_scale(), 0.0);
        assert!(!s.int_scale());
        let raw = s.visuals_to_json();
        let mut loaded = Settings::default();
        assert!(loaded.apply_visuals_json(&raw));
        assert_eq!(
            (
                loaded.bloom,
                loaded.rain,
                loaded.shake,
                loaded.film_grain,
                loaded.scale,
                loaded.colorblind,
                loaded.outline,
                loaded.reduced_flash,
                loaded.instant_movement,
            ),
            (false, false, 0, false, 1, 2, 2, true, false)
        );
        // The binary record keeps its old layout: it carries every field but this one.
        let binary = Settings::from_bytes(&s.to_bytes()).unwrap();
        assert_eq!(
            binary,
            Settings {
                instant_movement: true,
                ..s
            }
        );
        // Partial + out-of-range JSON clamps cleanly and fills missing fields from defaults.
        let mut partial = Settings::default();
        assert!(
            partial.apply_visuals_json(r#"{"shake":99,"outline":9,"colorblind":7,"bloom":false}"#)
        );
        assert_eq!(partial.shake, 2);
        assert_eq!(partial.outline, 2);
        assert_eq!(partial.colorblind, 3);
        assert!(!partial.bloom);
        assert!(partial.rain);
        assert!(
            partial.instant_movement,
            "on in records saved before it existed"
        );
        // Corrupt or oversized JSON is safely ignored.
        let before = partial.clone();
        assert!(!partial.apply_visuals_json("{broken"));
        assert!(!partial.apply_visuals_json(&" ".repeat(MAX_VISUALS_STORAGE_BYTES + 1)));
        assert_eq!(partial, before);
    }
}
