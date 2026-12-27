//! Level codec and validator (tech §3.6, CD §4.2).
//!
//! Three forms of one [`LevelData`]:
//! - **`LevelBlob`** (canonical, hashed into [`BlobHash`], sent on the wire):
//!   `deflate(postcard{meta, w, h, runs})`, where `runs` is the row-major material grid as
//!   maximal `(mat, len)` runs.
//! - **PNG cartridge**: 8-bit indexed PNG, palette index = material id, palette colours = material
//!   display colours ([`level_palette`]), metadata JSON (integers and strings only) in the private
//!   ancillary chunk `arLv`. Index 0 (Air) is transparent.
//! - **Share code**: `arl1.<lowercase hex of LevelBlob>` (`artificer-spec.md` §12).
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
/// Artificers map share-code prefix (`artificer-spec.md` §12).
pub const LEVEL_CODE_PREFIX: &str = "arl1";
/// Smallest level accepted (`Map-0` locked bounds).
pub const LEVEL_MIN_W: u16 = 256;
pub const LEVEL_MIN_H: u16 = 160;
/// Widest and tallest level accepted (tech §2.3 hard cap, `Map-0` locked bounds).
pub const LEVEL_MAX_W: u16 = 1024;
pub const LEVEL_MAX_H: u16 = 576;
/// Chunk alignment required for custom map widths and heights (32 px; preset Medium `768×432`
/// is explicitly whitelisted since `432 % 32 == 16`).
pub const LEVEL_ALIGN: u16 = 32;
/// Quick preset dimensions (`Map-0`).
pub const MAP_SIZE_SMALL: (u16, u16) = (512, 288);
pub const MAP_SIZE_MEDIUM: (u16, u16) = (768, 432);
pub const MAP_SIZE_LARGE: (u16, u16) = (1024, 576);
/// Cell-count tier cutoffs (`Map-0` / `Bench-SML-SIM16`).
pub const MAP_TIER_SMALL_MAX_CELLS: u32 = 200_000;
pub const MAP_TIER_MEDIUM_MAX_CELLS: u32 = 400_000;
/// Non-blocking soft mobile advisory begins strictly above this cell count (`> 250_000`).
pub const MOBILE_SOFT_ADVISORY_THRESHOLD_CELLS: u32 = 250_000;
/// Open-session cell cap (Fable ruling): keeps open sessions safely under `Live-2`'s `1 MiB`
/// compressed snapshot cap (`768 × 432 = 331_776`).
pub const OPEN_SESSION_MAX_CELLS: u32 = (MAP_SIZE_MEDIUM.0 as u32) * (MAP_SIZE_MEDIUM.1 as u32);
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

/// Quick map-size presets (`Map-0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapSizePreset {
    Small,
    Medium,
    Large,
}

impl MapSizePreset {
    pub const ALL: [MapSizePreset; 3] = [
        MapSizePreset::Small,
        MapSizePreset::Medium,
        MapSizePreset::Large,
    ];

    pub const fn dims(self) -> (u16, u16) {
        match self {
            MapSizePreset::Small => MAP_SIZE_SMALL,
            MapSizePreset::Medium => MAP_SIZE_MEDIUM,
            MapSizePreset::Large => MAP_SIZE_LARGE,
        }
    }

    pub const fn cells(self) -> u32 {
        let (w, h) = self.dims();
        map_cells(w, h)
    }

    pub const fn from_dims(w: u16, h: u16) -> Option<MapSizePreset> {
        match (w, h) {
            MAP_SIZE_SMALL => Some(MapSizePreset::Small),
            MAP_SIZE_MEDIUM => Some(MapSizePreset::Medium),
            MAP_SIZE_LARGE => Some(MapSizePreset::Large),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            MapSizePreset::Small => "Small",
            MapSizePreset::Medium => "Medium",
            MapSizePreset::Large => "Large",
        }
    }
}

/// Cell-count tier for lobby labels and performance guidance (`Map-0` / `Bench-SML-SIM16`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapSizeTier {
    /// `cells <= 200_000` (no phone warning).
    Small,
    /// `200_001..=400_000` (soft non-blocking mobile advisory when `cells > 250_000`).
    Medium,
    /// `> 400_000` up to `589_824` (strong non-blocking phone warning).
    Large,
}

impl MapSizeTier {
    pub const fn of_cells(cells: u32) -> MapSizeTier {
        if cells <= MAP_TIER_SMALL_MAX_CELLS {
            MapSizeTier::Small
        } else if cells <= MAP_TIER_MEDIUM_MAX_CELLS {
            MapSizeTier::Medium
        } else {
            MapSizeTier::Large
        }
    }

    pub const fn of_dims(w: u16, h: u16) -> MapSizeTier {
        MapSizeTier::of_cells(map_cells(w, h))
    }

    pub const fn label(self) -> &'static str {
        match self {
            MapSizeTier::Small => "Small",
            MapSizeTier::Medium => "Medium",
            MapSizeTier::Large => "Large",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            MapSizeTier::Small => "S",
            MapSizeTier::Medium => "M",
            MapSizeTier::Large => "L",
        }
    }
}

/// Suggested players for the shape (seats-and-keys §1.4). One player
/// per 288×144 cells, rounded, with at least 64 pixels of horizontal room.
/// This is map guidance only. It does not change room capacity or Start.
pub fn suggested_players(w: u16, h: u16) -> (u8, u8) {
    let area = (map_cells(w, h) + 20_736) / 41_472;
    let width = u32::from(w) / 64;
    let high = area.min(width).clamp(2, 254) as u8;
    (high.div_ceil(2).max(2), high)
}

/// Non-blocking mobile performance advisory derived from a map's cell count (`Map-0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileMapAdvisory {
    /// `cells <= 250_000`: no phone warning.
    None,
    /// `250_001..=400_000`: soft non-blocking advisory.
    Soft,
    /// `> 400_000`: strong non-blocking phone warning.
    Strong,
}

impl MobileMapAdvisory {
    pub const fn of_cells(cells: u32) -> MobileMapAdvisory {
        if cells <= MOBILE_SOFT_ADVISORY_THRESHOLD_CELLS {
            MobileMapAdvisory::None
        } else if cells <= MAP_TIER_MEDIUM_MAX_CELLS {
            MobileMapAdvisory::Soft
        } else {
            MobileMapAdvisory::Strong
        }
    }

    pub const fn of_dims(w: u16, h: u16) -> MobileMapAdvisory {
        MobileMapAdvisory::of_cells(map_cells(w, h))
    }

    pub const fn message(self) -> Option<&'static str> {
        match self {
            MobileMapAdvisory::None => None,
            MobileMapAdvisory::Soft => {
                Some("Medium map — big liquid floods may slow down on older phones.")
            }
            MobileMapAdvisory::Strong => Some(
                "Large map — designed for desktop; phones may drop frames during big reactions.",
            ),
        }
    }
}

/// Why a map's `(w, h)` dimensions failed `Map-0` validation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MapSizeError {
    /// Outside `256..=1024` × `160..=576`.
    OutOfBounds { w: u32, h: u32 },
    /// Not 32-px aligned (and not the whitelisted `768×432` Medium preset).
    BadAlignment { w: u16, h: u16 },
    /// Aspect ratio outside `1:2`..=`4:1` (`w * 2 >= h && w <= h * 4`).
    BadAspect { w: u16, h: u16 },
}

/// Total cell count (`w × h`) in `u32`.
pub const fn map_cells(w: u16, h: u16) -> u32 {
    (w as u32) * (h as u32)
}

/// True when `(w, h)` satisfies the `Map-0` alignment rule:
/// `w % 32 == 0 && (h % 32 == 0 || (w == 768 && h == 432))`.
pub const fn is_aligned_map_size(w: u16, h: u16) -> bool {
    w.is_multiple_of(LEVEL_ALIGN)
        && (h.is_multiple_of(LEVEL_ALIGN) || (w == MAP_SIZE_MEDIUM.0 && h == MAP_SIZE_MEDIUM.1))
}

/// True when `(w, h)` satisfies the integer-only `1:2`..=`4:1` aspect ratio check:
/// `w * 2 >= h && w <= h * 4`.
pub const fn is_valid_map_aspect(w: u16, h: u16) -> bool {
    let w = w as u32;
    let h = h as u32;
    w > 0 && h > 0 && w * 2 >= h && w <= h * 4
}

/// Validates map dimensions against `Map-0` bounds, alignment, and aspect ratio.
pub const fn validate_map_dimensions_u32(w: u32, h: u32) -> Result<(), MapSizeError> {
    if w < LEVEL_MIN_W as u32
        || w > LEVEL_MAX_W as u32
        || h < LEVEL_MIN_H as u32
        || h > LEVEL_MAX_H as u32
    {
        return Err(MapSizeError::OutOfBounds { w, h });
    }
    let w16 = w as u16;
    let h16 = h as u16;
    if !is_aligned_map_size(w16, h16) {
        return Err(MapSizeError::BadAlignment { w: w16, h: h16 });
    }
    if !is_valid_map_aspect(w16, h16) {
        return Err(MapSizeError::BadAspect { w: w16, h: h16 });
    }
    Ok(())
}

/// Validates `u16` map dimensions against `Map-0` bounds, alignment, and aspect ratio.
pub const fn validate_map_dimensions(w: u16, h: u16) -> Result<(), MapSizeError> {
    validate_map_dimensions_u32(w as u32, h as u32)
}

/// True when `(w, h)` is a valid map size whose cell count fits within
/// [`OPEN_SESSION_MAX_CELLS`] (`<= 768 × 432 = 331_776`).
pub const fn fits_open_session(w: u16, h: u16) -> bool {
    validate_map_dimensions(w, h).is_ok() && map_cells(w, h) <= OPEN_SESSION_MAX_CELLS
}

/// Level metadata (tech §3.6). Serialised as JSON in `arLv` and as postcard in `LevelBlob`.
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
    /// Too large, not valid `arl1.` hex/deflate/postcard/PNG, or trailing bytes.
    Malformed,
    /// A retired legacy `bs*` share code (e.g. `bsl1.`); refused without conversion.
    OldCode,
    /// PNG without an `arLv` chunk, or metadata that is not valid JSON of the right shape.
    BadMetadata,
    /// Width or height is outside `256..=1024` × `160..=576`.
    OutOfBounds { w: u32, h: u32 },
    /// Width or height is not 32-px aligned (and not the whitelisted `768×432` Medium preset).
    BadAlignment { w: u16, h: u16 },
    /// Aspect ratio is outside `1:2`..=`4:1` (`w * 2 >= h && w <= h * 4`).
    BadAspect { w: u16, h: u16 },
    /// Cell buffer or runs do not cover the `w × h` grid canonically.
    BadGrid,
    /// A cell or palette index that cannot be a material (≥ 64; 240–255 are reserved markers).
    BadIndex(u8),
}

impl From<MapSizeError> for LevelCodecError {
    fn from(err: MapSizeError) -> Self {
        match err {
            MapSizeError::OutOfBounds { w, h } => LevelCodecError::OutOfBounds { w, h },
            MapSizeError::BadAlignment { w, h } => LevelCodecError::BadAlignment { w, h },
            MapSizeError::BadAspect { w, h } => LevelCodecError::BadAspect { w, h },
        }
    }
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
    /// Validates `(self.w, self.h)` against `Map-0` bounds, alignment, and aspect ratio.
    pub const fn validate_dimensions(&self) -> Result<(), MapSizeError> {
        validate_map_dimensions(self.w, self.h)
    }

    /// Total cell count (`w × h`).
    pub const fn cell_count(&self) -> u32 {
        map_cells(self.w, self.h)
    }

    /// Lobby size tier (`Small` / `Medium` / `Large`) from cell count.
    pub const fn size_tier(&self) -> MapSizeTier {
        MapSizeTier::of_dims(self.w, self.h)
    }

    /// Non-blocking mobile performance advisory from cell count.
    pub const fn mobile_advisory(&self) -> MobileMapAdvisory {
        MobileMapAdvisory::of_dims(self.w, self.h)
    }

    /// Matching quick preset (`Small`, `Medium`, `Large`), if any.
    pub const fn size_preset(&self) -> Option<MapSizePreset> {
        MapSizePreset::from_dims(self.w, self.h)
    }

    /// True when this level's dimensions are valid and fit within [`OPEN_SESSION_MAX_CELLS`].
    pub const fn fits_open_session(&self) -> bool {
        fits_open_session(self.w, self.h)
    }

    fn check_grid(&self) -> Result<(), LevelCodecError> {
        validate_map_dimensions(self.w, self.h)?;
        if self.cells.len() != usize::from(self.w) * usize::from(self.h) {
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
        validate_map_dimensions(wire.w, wire.h)?;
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

    /// The text share code: `arl1.<lowercase hex of LevelBlob>` (`artificer-spec.md` §12).
    pub fn to_share_code(&self) -> Result<String, LevelCodecError> {
        Ok(encode_hex_share_code(LEVEL_CODE_PREFIX, &self.to_blob()?))
    }

    /// Decodes an `arl1.` share code (whitespace ignored, case-insensitive). Refuses legacy `bs*`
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
        pngx::encode(&img, *b"arLv", &meta).ok_or(LevelCodecError::Malformed)
    }

    /// Reads a PNG cartridge. Palette colours are ignored (index = material id).
    pub fn from_png(bytes: &[u8]) -> Result<LevelData, LevelCodecError> {
        let (img, meta) = pngx::decode_checked(bytes, *b"arLv", |w, h| {
            validate_map_dimensions_u32(w, h).map_err(LevelCodecError::from)
        })
        .map_err(|e| match e {
            pngx::DecodeError::Malformed => LevelCodecError::Malformed,
            pngx::DecodeError::Check(err) => err,
        })?;
        let meta = meta.ok_or(LevelCodecError::BadMetadata)?;
        let meta: LevelMeta =
            serde_json::from_slice(&meta).map_err(|_| LevelCodecError::BadMetadata)?;
        let level = LevelData {
            meta,
            // Bounded by `validate_map_dimensions_u32`.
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
            piece_set: crate::pieces::key(self),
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
