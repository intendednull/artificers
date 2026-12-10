//! Presentation data (tech §11): `render.ron`, `theme.ron` and the synth patches of
//! `audio.ron`. Owned by the creative lead; read by the client. Never reaches the sim or
//! `content_hash`, so decimals are fine here.
//!
//! `audio.ron` is shared: this module reads its `patches` (synth recipes, UA §2.2–§2.4); the
//! `audio` crate reads its `director` section (voice caps, buses, event → patch bindings). Each
//! side ignores the other's fields.

use serde::{Deserialize, Serialize};

use crate::schema::Name;

/// Everything presentation-only, as loaded by [`crate::load_presentation`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Presentation {
    pub render: RenderConsts,
    pub theme: Theme,
    pub audio: AudioPatches,
}

// ---------------------------------------------------------------------------------------------
// render.ron (UA §1.3)

/// Shading and post constants: uniforms of the world, light and post passes (tech §11.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Render")]
pub struct RenderConsts {
    /// Exposed top edge (air above solid): brightness `+pct`, 1 px.
    pub top_rim_pct: u8,
    /// Exposed bottom edge (air below solid): brightness `-pct`, 1 px.
    pub under_shadow_pct: u8,
    /// Solid pixels at least this deep darken by `inner_occlusion_pct`.
    pub inner_occlusion_depth: u8,
    pub inner_occlusion_pct: u8,
    /// Solids touching one of these materials get the wet sheen.
    pub wet_sheen_with: Vec<Name>,
    pub wet_sheen_pct: u8,
    /// Emissive buffer downsampling factor (4 = quarter resolution).
    pub bloom_downsample: u8,
    pub bloom_blur_passes: u8,
    /// Gaussian radius in emissive-buffer pixels.
    pub bloom_radius: f32,
    pub bloom_strength: f32,
    /// Gaslamp flicker noise frequency range, Hz.
    pub flicker_hz: (f32, f32),
    /// Max vignette opacity at the corners, percent.
    pub vignette_pct: u8,
    /// Film/parchment grain strength when the Settings toggle is on, percent.
    pub grain_pct: u8,
    /// Player rim outline colours by seat (UA §1.4), `#RRGGBB`.
    pub player_colors: Vec<String>,
    pub outline_px: u8,
    pub rain: Rain,
    /// Stepped inner depth occlusion by distance to the nearest exposed (non-solid) cell:
    /// `(min depth px, darken %)`, ascending. When non-empty it replaces
    /// `inner_occlusion_depth`/`inner_occlusion_pct`.
    #[serde(default)]
    pub occlusion_steps: Vec<(u8, u8)>,
    /// Second under-shadow row (the row above the 1 px under-shadow), darken %. 0 = off.
    #[serde(default)]
    pub under_shadow_2_pct: u8,
    /// Warm top rim for the listed materials instead of the cool `top_rim_pct` one.
    #[serde(default)]
    pub warm_rim: Option<WarmRim>,
    /// Colour tint of the wet sheen per wetting material (`#RRGGBB`, mixed at `wet_sheen_pct`).
    /// Wetting materials without an entry brighten untinted.
    #[serde(default)]
    pub wet_sheen_tints: Vec<(Name, String)>,
    /// Backdrop colours (zenith, mid structures, horizon), `#RRGGBB`.
    #[serde(default)]
    pub backdrop: Option<BackdropColors>,
    /// C3 light pass and post tunables. `None`: the client's built-in defaults.
    #[serde(default)]
    pub lighting: Option<Lighting>,
    /// C3 impact juice tunables (CD §5.4). `None`: the client's built-in defaults.
    #[serde(default)]
    pub juice: Option<Juice>,
}

/// Light pass and post (CD §5.1, UA §1.3; Neon's C3 list). Radii are in sim pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lighting {
    /// How strongly the light buffer brightens the surfaces it falls on (multiplies albedo).
    pub gain: f32,
    /// Flicker depth on `Flicker` materials, ± percent.
    pub flicker_pct: u8,
    /// Sprite lights: `(radius, strength)`.
    pub wand_tip: (u8, f32),
    pub eyes: (u8, f32),
    /// Projectiles: `(min radius, max radius, strength)`.
    pub projectile: (u8, u8, f32),
    /// Explosion flash radius `(min, max)`, scaled by blast radius.
    pub explosion: (u8, u8),
    /// Explosion flash decay, frames at 60 Hz.
    pub explosion_frames: u8,
    /// Reduced-flash setting: cap on explosion/lightning light strength.
    pub reduced_flash_max: f32,
    /// Vignette ramp `(start, end)` as percent of the half-diagonal.
    pub vignette_radius_pct: (u8, u8),
}

/// Impact juice (CD §5.4; Neon's C3 list). Presentation only: never feeds the sim.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Juice {
    /// Trauma lost per second.
    pub trauma_decay: f32,
    /// Shake offset at trauma 1 (offset = trauma² × this), sim pixels.
    pub shake_px: f32,
    /// Trauma added per event.
    pub kick_impact: f32,
    pub kick_bomb: f32,
    pub kick_chain: f32,
    pub kick_knockout: f32,
    pub kick_sudden_death: f32,
    /// Blasts at least this radius count as a bomb (otherwise a chain blast).
    pub bomb_radius: u8,
    /// Render-side hitstop, ms: `(heavy blast / conduct / overcast, knockout / multi-kill)`.
    pub hitstop_ms: (u8, u8),
    pub particle_cap: u16,
    /// Blast embers `(min, max)` and their colour ramp over life.
    pub embers: (u8, u8),
    pub ember_ramp: Vec<String>,
    /// Damage numbers: glyph height (sim px), rise (sim px), lifetime and DoT batching (ms).
    pub number_px: u8,
    pub number_rise_px: u8,
    pub number_ms: u16,
    pub number_batch_ms: u16,
    /// Number colour by damage kind (`Impact`, `Blast`, `Burn`, `Corrode`, `Shock`, `Choke`,
    /// `Backfire`, `Fall`, `Self`), `#RRGGBB`.
    pub number_colors: Vec<(String, String)>,
    /// Callout banners: glyph height (screen px), lifetime (ms), colours (normal, self-inflicted).
    pub callout_px: u8,
    pub callout_ms: u16,
    pub callout_colors: (String, String),
    /// Turn damage that earns `ALCHEMICAL MASTERPIECE!` through a chain.
    pub masterpiece_dmg: u16,
    /// Aim arc: length (ms of flight), a dot every N ticks, colour, Overcast colour, scatter °.
    pub arc_ms: u16,
    pub arc_every: u8,
    pub arc_color: String,
    pub arc_overcast_color: String,
    pub arc_scatter_deg: u8,
}

/// A warm gaslamp top rim (UA §1.3) for wood-and-earth materials.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarmRim {
    /// Brightness `+pct`.
    pub pct: u8,
    /// Tint colour `#RRGGBB`, mixed in at `tint_pct`.
    pub tint: String,
    pub tint_pct: u8,
    pub with: Vec<Name>,
}

/// Parallax backdrop palette (UA §1.3, CD §5.1: 8–18 % luminance).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BackdropColors {
    pub zenith: String,
    pub mid: String,
    pub horizon: String,
}

/// Noir rain parameters (backdrop pass).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rain {
    /// Drops per 100 columns per second.
    pub density: u16,
    /// Fall speed, px/s.
    pub speed: f32,
    /// Slant, degrees from vertical.
    pub angle_deg: f32,
    pub color: String,
    pub alpha_pct: u8,
    /// Extra slant per unit of wind, up to `±wind_deg` at full wind.
    #[serde(default)]
    pub wind_deg: f32,
    /// Streak layers, front to back. Empty: one layer at `alpha_pct`.
    #[serde(default)]
    pub layers: Vec<RainLayer>,
    /// Splash ticks on exposed roofs, percent alpha. 0 = off.
    #[serde(default)]
    pub splash_pct: u8,
}

/// One rain layer: streak length range (px) and alpha.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RainLayer {
    pub len: (u8, u8),
    pub alpha_pct: u8,
}

// ---------------------------------------------------------------------------------------------
// theme.ron (UA §1.2 A)

/// UI theme for the `bevy_ui` view (tech §11.1). The `ui` model never names a colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Theme")]
pub struct Theme {
    /// `noir.*` colour tokens: `("noir.void", "#090A0F")`.
    pub colors: Vec<(String, String)>,
    pub fonts: Fonts,
    /// 9-slice frames by name.
    pub frames: Vec<Frame>,
    /// Spacing scale in logical px (`space.0`, `space.1` …).
    pub spacing: Vec<u8>,
}

impl Theme {
    /// The hex value of a colour token.
    pub fn color(&self, token: &str) -> Option<&str> {
        self.colors
            .iter()
            .find(|(t, _)| t == token)
            .map(|(_, c)| c.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fonts {
    /// Asset path of the header (pixel) font.
    pub header: String,
    pub body: String,
    /// Base size in logical px; headers use multiples.
    pub size: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Frame")]
pub struct Frame {
    pub name: String,
    /// Fill and border colour tokens.
    pub fill: String,
    pub border: String,
    pub border_px: u8,
    /// 9-slice inset in px.
    pub slice: u8,
}

// ---------------------------------------------------------------------------------------------
// audio.ron `patches` (UA §2.2–§2.4)

/// The synth side of `audio.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Audio")]
pub struct AudioPatches {
    pub patches: Vec<Patch>,
}

/// One procedural sound: layers summed, then sent to the bus the director assigns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Patch")]
pub struct Patch {
    /// Referenced by the director (reaction sfx classes use the class name).
    pub name: String,
    pub layers: Vec<Layer>,
    /// Continuous loop driven by a level (e.g. `fire_intensity`), not a one-shot.
    #[serde(default)]
    pub looped: bool,
    /// Convolution tail (cellar reverb) send, percent.
    #[serde(default)]
    pub reverb_pct: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Layer")]
pub struct Layer {
    pub source: Source,
    #[serde(default)]
    pub filter: Option<Filter>,
    pub env: Env,
    /// Layer gain, dB.
    #[serde(default)]
    pub gain_db: f32,
    /// Start offset after the trigger, ms.
    #[serde(default)]
    pub delay_ms: u16,
    /// Amplitude modulation rate (bubble pops, flutter), Hz.
    #[serde(default)]
    pub am_hz: Option<f32>,
    /// Bit-crush depth.
    #[serde(default)]
    pub crush_bits: Option<u8>,
    /// Soft-clip drive, percent.
    #[serde(default)]
    pub drive_pct: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    /// Oscillator with a pitch path in Hz over `Env` length.
    Osc {
        wave: Wave,
        hz: Sweep,
    },
    Noise(NoiseColor),
    /// Sum of fixed partials (Hz), e.g. glass.
    Partials(Vec<f32>),
    /// FM: carrier path, modulator ratio and index.
    Fm {
        hz: Sweep,
        ratio: f32,
        index: f32,
    },
    /// Stochastic clicks per second, filtered by the layer filter.
    Clicks {
        rate: (f32, f32),
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wave {
    Sine,
    Triangle,
    Saw,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoiseColor {
    White,
    Pink,
    Brown,
}

/// A frequency path: `points` reached in equal steps over `ms` (a single point = constant).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sweep {
    pub points: Vec<f32>,
    #[serde(default)]
    pub ms: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub kind: FilterKind,
    pub hz: Sweep,
    #[serde(default = "default_q")]
    pub q: f32,
}

fn default_q() -> f32 {
    0.707
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterKind {
    Lowpass,
    Highpass,
    Bandpass,
}

/// ADSR in ms; `sustain` 0..=1. A one-shot's length is `attack + decay + release`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Env {
    #[serde(default)]
    pub attack_ms: u16,
    pub decay_ms: u16,
    #[serde(default)]
    pub sustain: f32,
    #[serde(default)]
    pub release_ms: u16,
    /// Reverse envelope (swell into the hit).
    #[serde(default)]
    pub reverse: bool,
}
