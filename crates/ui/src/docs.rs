//! Editor documents (level blueprint, skin), persisted settings, their validators and share
//! codes.
//!
//! Byte formats here are **interim**: postcard via `proto::encode`, run-length encoded cells,
//! and share codes as `<prefix>.<hex>`. Track B2 owns the real `LevelBlob` and skin codecs
//! (tech §3.6); when they land, `LevelDoc::to_bytes`/`from_bytes` and the skin pair switch to them
//! and the model does not change.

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

/// One failed level-validator rule. `rule` is the `err.canvas.<rule>` slot name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleFailure {
    pub rule: &'static str,
    pub message: String,
}

impl LevelDoc {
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
        for sx in [96u16, 416] {
            // Stand on the highest ground under the 16 px headroom box, with a stone pedestal
            // column so the footing is solid.
            let top = (sx - SPAWN_CLEAR_W / 2..sx + SPAWN_CLEAR_W / 2)
                .map(|x| top_at(&d, x))
                .min()
                .unwrap_or(d.h);
            for y in top..top_at(&d, sx) {
                d.set(sx, y, stone.0);
            }
            d.spawns.push((sx, top.saturating_sub(1)));
        }
        d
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
                    crowded.join(", ")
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
                    unsafe_.join(", ")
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

    /// Interim canonical bytes (see the module docs).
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
        let wire: LevelWire = proto::decode(bytes).ok()?;
        if wire.w == 0 || wire.h == 0 || wire.w > 1024 || wire.h > 576 || wire.spawns.len() > 6 {
            return None;
        }
        let total = usize::from(wire.w) * usize::from(wire.h);
        let mut cells = Vec::with_capacity(total);
        for (v, n) in wire.runs {
            let n = usize::try_from(n).ok()?;
            if cells.len() + n > total {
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
/// Curated palette size; pixel values are `0` transparent, `1..=24` palette, `25` custom hex.
pub const PALETTE_LEN: u8 = 24;
pub const CUSTOM_COLOUR: u8 = 25;
/// Maximum epitaph length in chars.
pub const EPITAPH_MAX: usize = 32;
/// Minimum robe fill for the anti-camouflage check.
pub const CORE_FILL_PCT: u32 = 40;

/// A artificer skin being edited in Pixel Wardrobe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkinDoc {
    /// One pixel grid per [`SKIN_LAYERS`] entry, row-major, sized by [`SKIN_SIZES`].
    pub layers: [Vec<u8>; 4],
    /// RGBA of pixel value [`CUSTOM_COLOUR`].
    pub custom: [u8; 4],
    pub epitaph: String,
}

impl SkinDoc {
    /// A deterministic preset look.
    pub fn preset(i: u8) -> SkinDoc {
        let layers = core::array::from_fn(|l| {
            let (w, h) = SKIN_SIZES[l];
            (0..h)
                .flat_map(|y| (0..w).map(move |x| (x, y)))
                .map(|(x, y)| {
                    // Robe and tombstone solid; hat a cone; spell a stick.
                    let on = match l {
                        0 => y >= 2 && x + y >= 8 && x <= 7 + y,
                        2 => y == 1 || y == 2,
                        _ => true,
                    };
                    if on {
                        1 + ((u16::from(i) * 5 + x / 3 + y / 4 + l as u16) % 24) as u8
                    } else {
                        0
                    }
                })
                .collect()
        });
        SkinDoc {
            layers,
            custom: [0, 0, 0, 255],
            epitaph: String::new(),
        }
    }

    /// Opaque share of the robe (the body core), percent.
    pub fn core_fill_pct(&self) -> u32 {
        let robe = &self.layers[1];
        let filled = robe.iter().filter(|&&p| p != 0).count() as u32;
        filled * 100 / (robe.len().max(1) as u32)
    }

    pub fn is_valid(&self) -> bool {
        self.core_fill_pct() >= CORE_FILL_PCT
            && self
                .layers
                .iter()
                .zip(SKIN_SIZES)
                .all(|(l, (w, h))| l.len() == usize::from(w) * usize::from(h))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        proto::encode(self)
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<SkinDoc> {
        let s: SkinDoc = proto::decode(bytes).ok()?;
        let sizes_ok = s
            .layers
            .iter()
            .zip(SKIN_SIZES)
            .all(|(l, (w, h))| l.len() == usize::from(w) * usize::from(h));
        let px_ok = s.layers.iter().flatten().all(|&p| p <= CUSTOM_COLOUR);
        (sizes_ok && px_ok && s.epitaph.chars().count() <= EPITAPH_MAX).then_some(s)
    }

    /// The tombstone layer as the sim's 1-bit mask.
    pub fn tombstone_mask(&self) -> sim::TombstoneMask {
        let mut m = [0u8; 21];
        for (i, &p) in self.layers[3].iter().enumerate().take(168) {
            if p != 0 {
                m[i / 8] |= 1 << (i % 8);
            }
        }
        sim::TombstoneMask(m)
    }
}

// ---------------------------------------------------------------------------------------------
// Settings

pub const SCALE_OPTIONS: &[&str] = &["Integer Crisp", "Smooth Fit"];
pub const COLORBLIND_OPTIONS: &[&str] = &["Default", "Deuteranopia", "Protanopia", "Tritanopia"];
pub const SHAKE_STEPS: &[u8] = &[0, 50, 100];

/// Device-local `localStorage` key for persisted audio mixer preferences (never synced in profiles).
pub const AUDIO_STORAGE_KEY: &str = "runebreak.audio.v1";
/// Maximum accepted payload size for `runebreak.audio.v1`.
pub const MAX_AUDIO_STORAGE_BYTES: usize = 2048;

/// Device-local `localStorage` key for persisted visuals & accessibility preferences.
pub const VISUALS_STORAGE_KEY: &str = "runebreak.visuals.v1";
/// Maximum accepted payload size for `runebreak.visuals.v1`.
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

    /// Serializes the device-local audio settings to `runebreak.audio.v1` JSON without requiring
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

    /// Tolerantly applies a `runebreak.audio.v1` JSON object onto this `Settings` struct.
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

    /// Serializes the device-local visuals & accessibility settings to `runebreak.visuals.v1` JSON
    /// without requiring `serde_json` in `crates/ui`.
    pub fn visuals_to_json(&self) -> String {
        format!(
            "{{\"version\":1,\"bloom\":{},\"rain\":{},\"shake\":{},\"film_grain\":{},\"scale\":{},\"colorblind\":{},\"outline\":{},\"reduced_flash\":{}}}",
            self.bloom,
            self.rain,
            usize::from(self.shake).min(SHAKE_STEPS.len() - 1),
            self.film_grain,
            usize::from(self.scale).min(SCALE_OPTIONS.len() - 1),
            usize::from(self.colorblind).min(COLORBLIND_OPTIONS.len() - 1),
            self.outline.clamp(1, 2),
            self.reduced_flash,
        )
    }

    /// Tolerantly applies a `runebreak.visuals.v1` JSON object onto this `Settings` struct.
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
}

struct ParsedAudioPrefs {
    master: u8,
    music: u8,
    ambience: u8,
    sfx: u8,
    ui: u8,
    muted: bool,
}

/// Minimal tolerant flat-object JSON parser for `runebreak.audio.v1` (avoids `serde_json` dep in `ui`).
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

/// Minimal tolerant flat-object JSON parser for `runebreak.visuals.v1` (avoids `serde_json` dep in `ui`).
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

/// 5+2 spellbook share code prefix (`artificer-spec.md` §4 & §12). Payload starts with version
/// byte `2` followed by `proto::encode(book)`.
pub const BOOK_CODE: &str = "rbb2";
/// Pre-5+2 (4-wand) spellbook code prefix, rejected with a dedicated `err.import.old_spellbook`.
pub const OLD_BOOK_CODE: &str = "bsb1";
pub const BOOK_FORMAT_VERSION: u8 = 2;
pub const LEVEL_CODE: &str = "bsl1";
pub const SKIN_CODE: &str = "bss1";

/// Reason a spellbook share code failed to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookCodeError {
    /// Legacy 4-wand `bsb1.` share code (`err.import.old_spellbook`).
    OldFormat,
    /// Malformed or unrecognized code (`err.import.invalid_spellbook`).
    Invalid,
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
    let body = proto::encode(book);
    let mut framed = Vec::with_capacity(1 + body.len());
    framed.push(BOOK_FORMAT_VERSION);
    framed.extend_from_slice(&body);
    share_code(BOOK_CODE, &framed)
}

pub fn parse_book_code_result(code: &str) -> Result<Spellbook, BookCodeError> {
    let trimmed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some((p, _)) = trimmed.split_once('.')
        && p.eq_ignore_ascii_case(OLD_BOOK_CODE)
    {
        return Err(BookCodeError::OldFormat);
    }
    let bytes = parse_share_code(BOOK_CODE, &trimmed).ok_or(BookCodeError::Invalid)?;
    let (&ver, payload) = bytes.split_first().ok_or(BookCodeError::Invalid)?;
    if ver != BOOK_FORMAT_VERSION {
        return Err(BookCodeError::Invalid);
    }
    proto::decode(payload).map_err(|_| BookCodeError::Invalid)
}

pub fn parse_book_code(code: &str) -> Option<Spellbook> {
    parse_book_code_result(code).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let c = share_code("rbb2", &[2, 0, 255, 16]);
        assert_eq!(c, "rbb2.0200ff10");
        assert_eq!(
            parse_share_code("rbb2", " RBB2.0200FF10 "),
            Some(vec![2, 0, 255, 16])
        );
        for bad in ["", "rbb2.", "rbb2.0", "bsl1.00", "rbb2.zz", "nonsense"] {
            assert_eq!(parse_share_code("rbb2", bad), None, "{bad}");
        }
    }

    #[test]
    fn book_code_uses_rbb2_and_flags_old_bsb1() {
        let book = sim::Tables::minimal().default_spellbook;
        let code = book_code(&book);
        assert!(code.starts_with("rbb2.02"), "{code}");
        assert_eq!(parse_book_code(&code), Some(book));
        assert_eq!(
            parse_book_code_result("bsb1.001122"),
            Err(BookCodeError::OldFormat)
        );
        assert_eq!(
            parse_book_code_result("rbb2.01deadbeef"),
            Err(BookCodeError::Invalid)
        );
    }

    #[test]
    fn skin_presets_are_valid_and_round_trip() {
        for i in 0..4 {
            let s = SkinDoc::preset(i);
            assert!(s.is_valid());
            assert_eq!(SkinDoc::from_bytes(&s.to_bytes()), Some(s));
        }
    }

    #[test]
    fn audio_prefs_json_round_trips_and_loads_tolerantly() {
        assert_eq!(AUDIO_STORAGE_KEY, "runebreak.audio.v1");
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
        assert_eq!(VISUALS_STORAGE_KEY, "runebreak.visuals.v1");
        let s = Settings {
            bloom: false,
            rain: false,
            shake: 0,
            film_grain: false,
            scale: 1,
            colorblind: 2,
            outline: 2,
            reduced_flash: true,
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
            ),
            (false, false, 0, false, 1, 2, 2, true)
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
        // Corrupt or oversized JSON is safely ignored.
        let before = partial.clone();
        assert!(!partial.apply_visuals_json("{broken"));
        assert!(!partial.apply_visuals_json(&" ".repeat(MAX_VISUALS_STORAGE_BYTES + 1)));
        assert_eq!(partial, before);
    }
}
