//! Level codec and validator (tech §3.6, CD §4.2).
//!
//! Three forms of one [`LevelData`]:
//! - **`LevelBlob`** (canonical, hashed into [`BlobHash`], sent on the wire):
//!   `deflate(postcard{meta, w, h, runs})`, where `runs` is the row-major material grid as
//!   maximal `(mat, len)` runs.
//! - **PNG cartridge**: 8-bit indexed PNG, palette index = material id, palette colours = material
//!   display colours ([`level_palette`]), metadata JSON (integers and strings only) in the private
//!   ancillary chunk `spLv`. Index 0 (Air) is transparent.
//! - **Share code**: `rbl1.<lowercase hex of LevelBlob>` (`artificer-spec.md` §12).
//!
//! **Spawn geometry** (CD §4.2): a spawn `(x, y)` is the cell at the artificer's feet, bottom centre.
//! Its clearance box is columns `x-8..=x+7`, rows `y-21..=y` (16×22), all `Air`; its footing is
//! row `y+1`, columns `x-4..=x+3` (8 px, the hitbox width), every cell `Solid` or `Powder` and
//! not tagged `Hazard` or `Explosive` (so not Lava, Acid, Fire, Ember or Gunpowder).

use serde::{Deserialize, Serialize};

use crate::pixel::{ShareCodeError, decode_hex_share_code, encode_hex_share_code};
use crate::pngx;
use crate::schema::ContentSet;
use crate::share::{deflate, from_postcard_exact, inflate, to_postcard};
use sim::tables::MatTags;
use sim::{BlobHash, Calamity, GravityPreset, MatId, Phase, Tables, WindPreset};

/// Current level format (`meta.format`).
pub const LEVEL_FORMAT: u16 = 1;
/// Runebreak map share-code prefix (`artificer-spec.md` §12).
pub const LEVEL_CODE_PREFIX: &str = "rbl1";
/// Widest and tallest level accepted (tech §2.3 hard cap).
pub const LEVEL_MAX_W: u16 = 1024;
pub const LEVEL_MAX_H: u16 = 576;
/// Largest canonical blob (tech §4.4 blob cap).
pub const LEVEL_BLOB_MAX: usize = 1 << 20;
/// Title and author lengths, in chars.
pub const TITLE_MAX: usize = 32;
pub const AUTHOR_MAX: usize = 24;
/// Spawn pedestals: CD §4.2.
pub const SPAWNS_MIN: usize = 2;
pub const SPAWNS_MAX: usize = 6;
/// Clearance box and footing (CD §4.2).
pub const CLEAR_W: u16 = 16;
pub const CLEAR_H: u16 = 22;
pub const FOOTING_W: u16 = 8;
/// Solid + powder share of the arena, percent (CD §4.2).
pub const DENSITY_MIN_PCT: u64 = 12;
pub const DENSITY_MAX_PCT: u64 = 72;

/// Level metadata (tech §3.6). Serialised as JSON in `spLv` and as postcard in `LevelBlob`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LevelMeta {
    pub format: u16,
    /// 1..=32 chars.
    pub title: String,
    /// 0..=24 chars.
    pub author: String,
    pub theme: LevelTheme,
    /// Default gravity for the lobby: 65, 100 or 135.
    pub gravity_pct: u16,
    /// Default wind for the lobby.
    pub wind_profile: WindProfile,
    /// Default sudden-death calamity for the lobby.
    pub sudden_death: SuddenDeathDefault,
    /// Spawn pedestals `[x, y]`; see the module docs for the geometry.
    pub spawns: Vec<[u16; 2]>,
}

/// Background theme (CD §4.2, UA `select.canvas.theme`). Cosmetic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelTheme {
    DrownedApothecary,
    CopperFoundry,
    ObsidianReliquary,
    GallowsBridges,
    FrozenCaldera,
    GaslampSpires,
}

/// Wind profile (UA `select.canvas.wind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindProfile {
    Calm,
    Gusty,
    Gale,
}

/// Default sudden-death mode a level suggests to the lobby.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuddenDeathDefault {
    Off,
    LavaTide,
    AlchemicalStorm,
    CeilingCollapse,
    ArcaneMeltdown,
}

impl LevelMeta {
    /// The lobby defaults this level suggests. `None` if `gravity_pct` is not a preset.
    pub fn gravity(&self) -> Option<GravityPreset> {
        match self.gravity_pct {
            65 => Some(GravityPreset::Low),
            100 => Some(GravityPreset::Normal),
            135 => Some(GravityPreset::Heavy),
            _ => None,
        }
    }

    pub fn wind(&self) -> WindPreset {
        match self.wind_profile {
            WindProfile::Calm => WindPreset::Calm,
            WindProfile::Gusty => WindPreset::Gusty,
            WindProfile::Gale => WindPreset::Gale,
        }
    }

    pub fn calamity(&self) -> Option<Calamity> {
        match self.sudden_death {
            SuddenDeathDefault::Off => None,
            SuddenDeathDefault::LavaTide => Some(Calamity::LavaTide),
            SuddenDeathDefault::AlchemicalStorm => Some(Calamity::AlchemicalStorm),
            SuddenDeathDefault::CeilingCollapse => Some(Calamity::CeilingCollapse),
            SuddenDeathDefault::ArcaneMeltdown => Some(Calamity::ArcaneMeltdown),
        }
    }

    /// Structural checks every decoder applies (not the CD §4.2 play rules).
    fn well_formed(&self) -> bool {
        let title = self.title.chars().count();
        self.format == LEVEL_FORMAT
            && (1..=TITLE_MAX).contains(&title)
            && self.author.chars().count() <= AUTHOR_MAX
            && self.gravity().is_some()
            // Decoding bound only; the play rule (2..=6) is `LevelRule::Spawns`.
            && self.spawns.len() <= 16
    }
}

/// A decoded level: metadata plus the material grid.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LevelData {
    pub meta: LevelMeta,
    pub w: u16,
    pub h: u16,
    /// Row-major, `w * h` long, row 0 at the top.
    pub cells: Vec<MatId>,
}

/// Why level bytes could not be decoded. All map to `err.canvas.import_failed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelCodecError {
    /// Too large, not valid `rbl1.` hex/deflate/postcard/PNG, or trailing bytes.
    Malformed,
    /// A retired legacy `bs*` share code (e.g. `bsl1.`); refused without conversion.
    OldCode,
    /// PNG without an `spLv` chunk, or metadata that is not valid JSON of the right shape.
    BadMetadata,
    /// Size outside 1..=1024 × 1..=576 or runs that do not cover the grid exactly.
    BadGrid,
    /// A cell or palette index that cannot be a material (≥ 64; 240–255 are reserved markers).
    BadIndex(u8),
}

impl LevelCodecError {
    pub const fn ui_id(self) -> &'static str {
        "err.canvas.import_failed"
    }
}

/// The level rules of CD §4.2. Each maps to a `err.canvas.<rule>` UI id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LevelRule {
    /// 2..=6 spawns (`err.canvas.spawns`).
    Spawns,
    /// 16×22 Air headroom at every spawn, inside the grid (`err.canvas.spawn_clearance`).
    SpawnClearance,
    /// 8 px of safe solid or powder footing under every spawn (`err.canvas.safe_footing`).
    SafeFooting,
    /// Solid + powder 12–72 % of the arena (`err.canvas.terrain_density`).
    TerrainDensity,
}

impl LevelRule {
    /// The `err.canvas.<rule>` suffix.
    pub const fn ui_suffix(self) -> &'static str {
        match self {
            LevelRule::Spawns => "spawns",
            LevelRule::SpawnClearance => "spawn_clearance",
            LevelRule::SafeFooting => "safe_footing",
            LevelRule::TerrainDensity => "terrain_density",
        }
    }

    /// The full UI id, e.g. `err.canvas.spawn_clearance`.
    pub fn ui_id(self) -> String {
        format!("err.canvas.{}", self.ui_suffix())
    }
}

/// One failed check; `spawn` is the offending pedestal's index for the per-spawn rules, so the
/// World Canvas can outline it in red (UA `badge.canvas.validator`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LevelFailure {
    pub rule: LevelRule,
    pub spawn: Option<u8>,
}

/// The validator's verdict: every failure, in rule then spawn order. Empty = playable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LevelReport {
    pub failures: Vec<LevelFailure>,
    /// Solid + powder cells, and the arena area (for the live checklist).
    pub dense_cells: u32,
    pub area: u32,
}

impl LevelReport {
    pub fn ok(&self) -> bool {
        self.failures.is_empty()
    }

    /// The distinct failed rules, sorted.
    pub fn rules(&self) -> Vec<LevelRule> {
        let mut r: Vec<LevelRule> = self.failures.iter().map(|f| f.rule).collect();
        r.dedup();
        r
    }
}

#[derive(Serialize, Deserialize)]
struct LevelWire {
    meta: LevelMeta,
    w: u16,
    h: u16,
    runs: Vec<(u8, u32)>,
}

impl LevelData {
    fn check_grid(&self) -> Result<(), LevelCodecError> {
        if !(1..=LEVEL_MAX_W).contains(&self.w)
            || !(1..=LEVEL_MAX_H).contains(&self.h)
            || self.cells.len() != usize::from(self.w) * usize::from(self.h)
        {
            return Err(LevelCodecError::BadGrid);
        }
        if let Some(m) = self.cells.iter().find(|m| m.0 >= MatId::LIMIT) {
            return Err(LevelCodecError::BadIndex(m.0));
        }
        if !self.meta.well_formed() {
            return Err(LevelCodecError::BadMetadata);
        }
        Ok(())
    }

    fn at(&self, x: u16, y: u16) -> MatId {
        self.cells[usize::from(y) * usize::from(self.w) + usize::from(x)]
    }

    /// The canonical `LevelBlob` bytes (the [`BlobHash`] input).
    pub fn to_blob(&self) -> Result<Vec<u8>, LevelCodecError> {
        self.check_grid()?;
        let mut runs: Vec<(u8, u32)> = Vec::new();
        for m in &self.cells {
            match runs.last_mut() {
                Some((mat, len)) if *mat == m.0 => *len += 1,
                _ => runs.push((m.0, 1)),
            }
        }
        let wire = LevelWire {
            meta: self.meta.clone(),
            w: self.w,
            h: self.h,
            runs,
        };
        let blob = deflate(&to_postcard(&wire));
        if blob.len() > LEVEL_BLOB_MAX {
            return Err(LevelCodecError::Malformed);
        }
        Ok(blob)
    }

    /// The blob's content address.
    pub fn blob_hash(&self) -> Result<BlobHash, LevelCodecError> {
        Ok(BlobHash::of(&self.to_blob()?))
    }

    /// Decodes a canonical `LevelBlob`. Strict: runs must be maximal and non-empty and cover
    /// the grid exactly, so a level has exactly one blob form (per deflate encoder).
    pub fn from_blob(blob: &[u8]) -> Result<LevelData, LevelCodecError> {
        if blob.len() > LEVEL_BLOB_MAX {
            return Err(LevelCodecError::Malformed);
        }
        // Worst case: 1024×576 single-cell runs at ≤ 4 bytes each, plus metadata.
        let raw = inflate(blob, 3 << 20).ok_or(LevelCodecError::Malformed)?;
        let wire: LevelWire = from_postcard_exact(&raw).ok_or(LevelCodecError::Malformed)?;
        if !(1..=LEVEL_MAX_W).contains(&wire.w) || !(1..=LEVEL_MAX_H).contains(&wire.h) {
            return Err(LevelCodecError::BadGrid);
        }
        let n = usize::from(wire.w) * usize::from(wire.h);
        let mut cells = Vec::with_capacity(n);
        let mut prev: Option<u8> = None;
        for &(mat, len) in &wire.runs {
            let len = len as usize;
            if len == 0 || prev == Some(mat) || len > n - cells.len() {
                return Err(LevelCodecError::BadGrid);
            }
            if mat >= MatId::LIMIT {
                return Err(LevelCodecError::BadIndex(mat));
            }
            cells.resize(cells.len() + len, MatId(mat));
            prev = Some(mat);
        }
        let level = LevelData {
            meta: wire.meta,
            w: wire.w,
            h: wire.h,
            cells,
        };
        level.check_grid()?;
        Ok(level)
    }

    /// The text share code: `rbl1.<lowercase hex of LevelBlob>` (`artificer-spec.md` §12).
    pub fn to_share_code(&self) -> Result<String, LevelCodecError> {
        Ok(encode_hex_share_code(LEVEL_CODE_PREFIX, &self.to_blob()?))
    }

    /// Decodes an `rbl1.` share code (whitespace ignored, case-insensitive). Refuses legacy `bs*`
    /// codes (e.g. `bsl1.`) with [`LevelCodecError::OldCode`].
    pub fn from_share_code(code: &str) -> Result<LevelData, LevelCodecError> {
        let blob =
            decode_hex_share_code(LEVEL_CODE_PREFIX, code, LEVEL_BLOB_MAX).map_err(
                |e| match e {
                    ShareCodeError::OldCode => LevelCodecError::OldCode,
                    ShareCodeError::Malformed => LevelCodecError::Malformed,
                },
            )?;
        LevelData::from_blob(&blob)
    }

    /// The PNG cartridge. `palette` comes from [`level_palette`]; it must cover every material
    /// id used.
    pub fn to_png(&self, palette: &[[u8; 3]]) -> Result<Vec<u8>, LevelCodecError> {
        self.check_grid()?;
        if self.cells.iter().any(|m| usize::from(m.0) >= palette.len()) {
            return Err(LevelCodecError::BadIndex(
                self.cells.iter().map(|m| m.0).max().unwrap_or(0),
            ));
        }
        let meta = serde_json::to_vec(&self.meta).map_err(|_| LevelCodecError::BadMetadata)?;
        let img = pngx::Indexed {
            w: u32::from(self.w),
            h: u32::from(self.h),
            px: self.cells.iter().map(|m| m.0).collect(),
            palette: palette.to_vec(),
        };
        pngx::encode(&img, *b"spLv", &meta).ok_or(LevelCodecError::Malformed)
    }

    /// Reads a PNG cartridge. Palette colours are ignored (index = material id).
    pub fn from_png(bytes: &[u8]) -> Result<LevelData, LevelCodecError> {
        let (img, meta) = pngx::decode(
            bytes,
            *b"spLv",
            u32::from(LEVEL_MAX_W),
            u32::from(LEVEL_MAX_H),
        )
        .ok_or(LevelCodecError::Malformed)?;
        let meta = meta.ok_or(LevelCodecError::BadMetadata)?;
        let meta: LevelMeta =
            serde_json::from_slice(&meta).map_err(|_| LevelCodecError::BadMetadata)?;
        let level = LevelData {
            meta,
            // Bounded by `pngx::decode`.
            w: img.w as u16,
            h: img.h as u16,
            cells: img.px.into_iter().map(MatId).collect(),
        };
        level.check_grid()?;
        Ok(level)
    }

    /// Runs the CD §4.2 rules against `tables`. Pure; never panics (spawns may lie anywhere).
    ///
    /// Material ids beyond `tables` count as neither dense nor safe footing; `resolve` rejects
    /// them separately.
    pub fn validate(&self, tables: &Tables) -> LevelReport {
        let mut failures = Vec::new();
        let n = self.meta.spawns.len();
        if !(SPAWNS_MIN..=SPAWNS_MAX).contains(&n) {
            failures.push(LevelFailure {
                rule: LevelRule::Spawns,
                spawn: None,
            });
        }
        let dense = |m: MatId| {
            tables
                .mat(m)
                .is_some_and(|p| matches!(p.phase, Phase::Solid | Phase::Powder))
        };
        let safe = |m: MatId| {
            dense(m)
                && tables
                    .mat(m)
                    .is_some_and(|p| !p.tags.intersects(MatTags::HAZARD | MatTags::EXPLOSIVE))
        };
        let mut clearance = Vec::new();
        let mut footing = Vec::new();
        for (i, &[x, y]) in self.meta.spawns.iter().enumerate().take(16) {
            let i = Some(i as u8); // ≤ 16
            let (x, y) = (i32::from(x), i32::from(y));
            let (w, h) = (i32::from(self.w), i32::from(self.h));
            let half = i32::from(CLEAR_W / 2);
            let x0 = x - half;
            let x1 = x + half - 1;
            let y0 = y - i32::from(CLEAR_H) + 1;
            let in_grid = x0 >= 0 && x1 < w && y0 >= 0 && y < h;
            let clear = in_grid
                && (y0..=y)
                    .all(|cy| (x0..=x1).all(|cx| self.at(cx as u16, cy as u16) == MatId::AIR));
            if !clear {
                clearance.push(LevelFailure {
                    rule: LevelRule::SpawnClearance,
                    spawn: i,
                });
            }
            let fy = y + 1;
            let fhalf = i32::from(FOOTING_W / 2);
            let solid_footing = fy >= 0
                && fy < h
                && x - fhalf >= 0
                && x + fhalf - 1 < w
                && (x - fhalf..x + fhalf).all(|cx| safe(self.at(cx as u16, fy as u16)));
            if !solid_footing {
                footing.push(LevelFailure {
                    rule: LevelRule::SafeFooting,
                    spawn: i,
                });
            }
        }
        failures.extend(clearance);
        failures.extend(footing);
        let dense_cells = self.cells.iter().filter(|m| dense(**m)).count() as u64; // ≤ 2^20
        let area = self.cells.len() as u64;
        if dense_cells * 100 < DENSITY_MIN_PCT * area || dense_cells * 100 > DENSITY_MAX_PCT * area
        {
            failures.push(LevelFailure {
                rule: LevelRule::TerrainDensity,
                spawn: None,
            });
        }
        LevelReport {
            failures,
            dense_cells: dense_cells as u32,
            area: area as u32,
        }
    }

    /// The sim's view: grid and spawns, no cosmetic metadata.
    pub fn to_sim(&self) -> sim::Level {
        sim::Level {
            w: self.w,
            h: self.h,
            cells: self.cells.clone(),
            spawns: self.meta.spawns.iter().map(|&[x, y]| (x, y)).collect(),
        }
    }
}

/// PNG palette for level cartridges: one colour per material id (the middle entry of its
/// `render.palette`), Air black (and transparent via `tRNS`).
pub fn level_palette(set: &ContentSet) -> Vec<[u8; 3]> {
    let mut out = vec![[0u8; 3]; set.materials.len()];
    for m in &set.materials {
        let p = &m.render.palette;
        if let (Some(slot), Some(c)) = (
            out.get_mut(usize::from(m.id)),
            p.get(p.len() / 2).and_then(|s| pngx::parse_hex(s)),
        ) {
            *slot = c;
        }
    }
    out
}
