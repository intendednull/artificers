//! C3 game feel from `SimEvent`s (CD §5.4, §1.3, §5.2; Neon's C3 list). Cosmetic only:
//! nothing here reads back into the sim, and all randomness is a local presentation PRNG.
//! Tunables: `render.ron` `juice` / `lighting` (built-in defaults when absent).
//!
//! - **Particles** (ring buffer, `particle_cap`): blast embers on the `ember_ramp` plus a 1 px
//!   shockwave ring, debris in the tones of what ringed the blast, impact chips, projectile
//!   trails, hover motes (amber in Retreat), stain drips, footstep/landing dust, a KO poof in
//!   the seat colour. Cell-sized sprites in the world target, so they are pixels too.
//! - **Lights** for the post pass: explosion flashes (`explosion_frames` decay), projectiles,
//!   the active spell tip, artificer eyes, glowing sparks. `reduced_flash` caps flash strength.
//! - **Damage numbers:** world hits update a single strip per player (damage.rs). Direct hits use Pixelify Sans, coloured by
//!   kind (`Self` for the caster's own damage), rising and popping; hits within
//!   `number_batch_ms` on one artificer sum into one number.
//! - **Callouts** (`SELF-OWN!`, `CONDUCTED!`, `FLOOR GONE!`, `ALCHEMICAL MASTERPIECE!`,
//!   `DOUBLE KO!`): Jacquard 12 banners, upper centre, once per turn each. Also sent as
//!   [`Callout`] messages, so the HUD can own the toast instead (see the C3 handoff).
//! - **Retreat countdown** (CD §5.2, diegetic): `Retreat 3` at the active artificer's feet
//!   (above the head is where damage numbers rise).
//! - **Aim guides:** opening volley paths, first contact and arena exits for the local artificer.
//! - **Shake:** trauma model, offset = trauma² × `shake_px`, kicked away from the blast,
//!   pixel-aligned, screen camera only; scaled by the `shake` setting (0/50/100).
//! - **Hitstop, render side only:** sets [`SimClock::hold`]; the views, cell uploads and juice
//!   hold still for 25/45 ms while the sim keeps ticking on schedule.

mod damage;
mod footing;
mod hover;
pub(crate) mod leader;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use bevy::text::FontSize;
use content::present::{Juice as JuiceTuning, Lighting};
use sim::{
    ArtificerId, ArtificerView, DamageKind, Px, ShotPreview, SimEvent, StampKind, TurnPhase,
};

use crate::camera::{CameraKick, CameraRig, SCREEN_LAYER, ScreenCamera};
use crate::config::Config;
use crate::elements::ProjectileShape;
use crate::game::{Actors, GameSet, SimClock, cell_to_world};
use crate::input::LocalInput;
use crate::palette::hex;
use crate::pointer::Pointer;
use crate::post::{Light, Lights, PostImpact, lighting, rain_blockers};
use crate::quad_batch::QuadBatch;
use crate::scene::{GameData, WorldSource};

const Z_SCORCH: f32 = 2.0;
/// Over the world cells, under clouds and actors.
const Z_DYE: f32 = 4.0;
const Z_PARTICLE: f32 = 12.0;
/// Balls and the marks on them, over the particles.
const Z_TIP: f32 = 12.01;
const Z_CORE_FLASH: f32 = 12.6;
const Z_ARC: f32 = 13.0;
const Z_TEXT: f32 = 50.0;
const INK: &str = "#090A0F";
const ASH: &str = "#4A4D5C";
const CHARCOAL: &str = "#252836";
const BONE: &str = "#E6DEC8";
pub(crate) const AMBER: &str = "#F2D086";
const GOLD_HOT: &str = "#FFE45E";
const CRIMSON_HOT: &str = "#FF4B3A";
const MOTE: &str = "#8F95A8";
const WARN: &str = "#D9483B";
/// Stain colours by `StatusKind` (Wet, Oiled, Burning, Corroding, Slimed, Choking, Chilled,
/// Shocked, Polymorphed), from the matching materials' glow/tones.
const STAINS: [&str; 9] = [
    "#5F8FC8", "#583E7A", "#FF8C24", "#80FF33", "#4AE3C6", "#5EDB4F", "#CFEFFA", "#7DF2FF",
    "#D99BFF",
];
/// Index of `Burning` in [`STAINS`]: its "drips" rise as embers.
const STAIN_BURNING: usize = 2;
/// Rolling window (seconds) in which consecutive explosions count as a single chain reaction.
const CHAIN_WINDOW_S: f32 = 0.95;
/// Hard caps on cosmetic sprite pools so FPS stays smooth on desktop and mobile.
const MAX_RING_PIXELS: usize = 1200;
const MAX_RINGS: usize = 64;
const MAX_FLASHES: usize = crate::post::MAX_LIGHTS;
const MAX_SCORCHES: usize = 72;
const MAX_CORE_FLASHES: usize = 40;
const MAX_PARTICLE_CAP: usize = 1536;
/// Maximum explosions per frame that receive full multi-layer VFX (subsequent blasts in the
/// same frame emit a compact spark pulse instead of overwriting the particle ring buffer).
const MAX_FULL_EXPLOSIONS_PER_FRAME: u32 = 3;
/// Hit-stop cooldown during sustained explosion chains so repeated blasts punch without freezing.
const CHAIN_HITSTOP_COOLDOWN_S: f32 = 0.55;
/// Slow-mo cooldown so sustained chains get a crisp dramatic beat instead of staying in 0.46x.
const SLOMO_COOLDOWN_S: f32 = 1.2;
/// Concentric identity ring pulse on match start and local TurnIntro (U1 §2).
const TURN_PULSE_S: f32 = 1.0;
const TURN_PULSE_FROM_PX: f32 = 10.0;
const TURN_PULSE_TO_PX: f32 = 28.0;
/// Persistent `▼ YOU` marker vertical bounce (U1 §2): ±2 cell-px at 2.5 Hz.
const YOU_BOUNCE_HZ: f32 = 2.5;
const YOU_BOUNCE_PX: f32 = 2.0;

/// The values Neon set in `render.ron`, for a `render.ron` without a `juice` block.
pub fn default_juice() -> JuiceTuning {
    let s = |v: &str| v.to_string();
    JuiceTuning {
        trauma_decay: 2.4,
        shake_px: 6.0,
        kick_impact: 0.18,
        kick_bomb: 0.45,
        kick_chain: 0.25,
        kick_knockout: 0.55,
        kick_sudden_death: 0.30,
        bomb_radius: 12,
        hitstop_ms: (25, 45),
        particle_cap: 512,
        embers: (12, 24),
        ember_ramp: vec![s("#FFD059"), s("#FF6A1A"), s("#2B2E3B")],
        number_px: 13,
        number_rise_px: 16,
        number_ms: 900,
        number_batch_ms: 250,
        number_colors: Vec::new(),
        callout_px: 36,
        callout_ms: 1800,
        callout_colors: (s(AMBER), s(WARN)),
        masterpiece_dmg: 45,
        arc_ms: 600,
        arc_every: 4,
        arc_color: s("#E4C07A"),
    }
}

/// Present when the UI view runs: its `hud.toast.callout` is the single callout renderer
/// (fed through `HudFacts.callout`), so juice draws no world-space banner.
#[derive(Resource, Clone, Copy, Debug)]
pub struct HudOwnsCallouts;

/// A highlight callout (CD §5.4) for the HUD toast (via `crate::play`) and audio stingers.
#[derive(Message, Clone, Debug)]
#[allow(dead_code)] // `at` / `self_inflicted`: for G2's stingers (backlog)
pub struct Callout {
    pub text: &'static str,
    /// Cell position it refers to.
    pub at: Vec2,
    pub self_inflicted: bool,
}

/// Presentation-only time dilation for dramatic chain-reaction peaks and KOs (Juice-1).
/// Strictly visual: never alters `Sim` ticks, determinism, or online lockstep.
#[derive(Resource, Debug, Clone, Copy)]
pub struct PresentationTimeScale {
    /// Current presentation `dt` multiplier (`0.45..=1.0`).
    pub scale: f32,
    remaining: f32,
    min_scale: f32,
}

impl Default for PresentationTimeScale {
    fn default() -> Self {
        Self {
            scale: 1.0,
            remaining: 0.0,
            min_scale: 1.0,
        }
    }
}

impl PresentationTimeScale {
    pub fn trigger(&mut self, target_scale: f32, duration_s: f32, enabled: bool) {
        if !enabled {
            *self = Self::default();
            return;
        }
        let target = target_scale.clamp(0.42, 1.0);
        let dur = duration_s.clamp(0.15, 0.50);
        if self.remaining <= 0.0 {
            self.min_scale = target;
            self.remaining = dur;
        } else {
            self.min_scale = self.min_scale.min(target);
            self.remaining = self.remaining.max(dur);
        }
        self.scale = self.min_scale;
    }

    pub fn step(&mut self, raw_dt: f32, enabled: bool) {
        if !enabled || self.remaining <= 0.0 {
            *self = Self::default();
            return;
        }
        self.remaining = (self.remaining - raw_dt.max(0.0)).max(0.0);
        if self.remaining <= 0.0 {
            *self = Self::default();
            return;
        }
        // Smooth ease back to 1.0 over the tail 110 ms so slow-mo exits cleanly.
        let tail = (self.remaining / 0.11).clamp(0.0, 1.0);
        self.scale = 1.0 - (1.0 - self.min_scale) * tail;
    }
}

/// Nonlinear blast-scaled trauma (Juice-1 BIG default).
fn blast_trauma(radius: u16, chain_count: u32, is_ultimate: bool) -> f32 {
    let r = f32::from(radius).max(1.0);
    let base = 0.42 + 0.42 * (r / 9.0).powf(1.30);
    let chain = if chain_count >= 2 {
        0.14 * ((chain_count - 1).min(6) as f32).powf(0.85)
    } else {
        0.0
    };
    let ult = if is_ultimate { 1.45 } else { 1.0 };
    ((base + chain) * ult).clamp(0.35, 1.0)
}

/// Directional camera kick strength in sim cells for a blast (Juice-1 BIG default).
fn blast_camera_kick_cells(radius: u16, chain_count: u32, is_ultimate: bool) -> f32 {
    let r = f32::from(radius).max(1.0);
    let base = (r / 9.0).powf(1.35) * 8.5;
    let chain = if chain_count >= 2 {
        1.8 * (chain_count - 1).min(5) as f32
    } else {
        0.0
    };
    let ult = if is_ultimate { 1.45 } else { 1.0 };
    ((base + chain) * ult).clamp(3.5, 21.0)
}

/// Taper factor applied to repeated blast shake and camera kick during long chain reactions.
/// Early blasts keep full punch; sustained bursts (e.g. a Gunpowder monolith) settle to a
/// readable rumble instead of slamming the viewport at full strength for seconds.
fn blast_chain_shake_scale(chain_count: u32) -> f32 {
    match chain_count {
        0..=2 => 1.0,
        3 => 0.72,
        4 => 0.50,
        n => (0.50 * 0.68_f32.powi((n - 4).min(8) as i32)).max(0.14),
    }
}

/// Maximum upward trauma target allowed as a blast chain stretches on.
/// Existing trauma above this cap decays smoothly instead of snapping down.
fn blast_chain_trauma_cap(chain_count: u32) -> f32 {
    match chain_count {
        0..=3 => 1.0,
        4..=6 => 0.76,
        7..=12 => 0.58,
        _ => 0.44,
    }
}

/// Hit-stop duration in milliseconds scaled by blast size, chain peak, and Ultimate status.
fn blast_hitstop_ms(radius: u16, chain_count: u32, is_ultimate: bool, reduced_flash: bool) -> u8 {
    let raw = if is_ultimate {
        70.0 + (f32::from(radius) * 0.6).min(5.0)
    } else if radius >= 9 {
        56.0 + (f32::from(radius - 9) * 3.0).min(16.0)
    } else if radius >= 6 {
        40.0 + f32::from(radius - 6) * 4.0 + if chain_count >= 3 { 14.0 } else { 0.0 }
    } else {
        0.0
    };
    let ms = raw.round().clamp(0.0, 75.0) as u8;
    if reduced_flash { ms.min(30) } else { ms }
}

/// Clamps full-screen impact flash & dynamic bloom spikes, strictly respecting `reduced_flash`.
fn clamp_post_impact(
    flash_rgb: Vec3,
    bloom_boost: f32,
    exposure_boost: f32,
    reduced_flash: bool,
) -> PostImpact {
    if reduced_flash {
        PostImpact {
            flash_rgb: Vec3::ZERO,
            bloom_boost: bloom_boost.clamp(0.0, 0.15),
            exposure_boost: exposure_boost.clamp(0.0, 0.05),
        }
    } else {
        PostImpact {
            flash_rgb: flash_rgb.clamp(Vec3::ZERO, Vec3::splat(0.14)),
            bloom_boost: bloom_boost.clamp(0.0, 2.25),
            exposure_boost: exposure_boost.clamp(0.0, 0.95),
        }
    }
}

/// Elastic scale-punch for popping damage numbers (`pop` decays `1.0 -> 0.0`).
fn damage_pop_scale(pop: f32, base_scale: f32) -> f32 {
    if pop <= 0.0 {
        return base_scale;
    }
    let t = (1.0 - pop).clamp(0.0, 1.0);
    let elastic = 1.0 + 0.92 * (-t * 5.6).exp() * (t * 15.5).cos();
    (base_scale * elastic).max(base_scale * 0.78)
}

/// Upward arc + brief apex hang before fading (`k` in `0..=1`).
fn damage_rise_curve(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    if k < 0.35 {
        let u = k / 0.35;
        1.0 - (1.0 - u).powi(3)
    } else if k < 0.72 {
        // Brief dramatic hang near apex so big numbers read crisply.
        let u = (k - 0.35) / 0.37;
        1.0 + 0.04 * u
    } else {
        let u = (k - 0.72) / 0.28;
        1.04 + 0.16 * u
    }
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    /// Cells, y down.
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max: f32,
    color: Color,
    /// Fade along the incandescent fireball ramp instead of holding `color`.
    ramp: bool,
    glow: bool,
    gravity: f32,
    resting: bool,
    size_from: f32,
    size_to: f32,
    drag: f32,
    sway: f32,
}

#[derive(Clone, Copy, Debug)]
struct Flash {
    cell: Vec2,
    color: Vec3,
    radius: f32,
    life: f32,
    max: f32,
}

#[derive(Clone, Copy, Debug)]
struct CoreFlash {
    cell: Vec2,
    size_from: f32,
    size_to: f32,
    age: f32,
    max: f32,
    color_hot: Color,
    color_cool: Color,
    rot: f32,
}

#[derive(Clone, Copy, Debug)]
struct ScorchDecal {
    cell: Vec2,
    size: f32,
    age: f32,
    max: f32,
    rot: f32,
}

#[derive(Clone, Copy, Debug)]
struct Ring {
    cell: Vec2,
    from: f32,
    to: f32,
    age: f32,
    max: f32,
    color: Color,
    alpha_from: f32,
    alpha_to: f32,
    thickness: f32,
    ease_out: bool,
    /// Optional artificer to stay centred on while expanding (local turn pulse).
    follow: Option<ArtificerId>,
}

/// Persistent world-space `▼ YOU` marker above a living local artificer (U1 §2).
struct YouMarker {
    artificer: ArtificerId,
    root: Entity,
    text_group: Entity,
    texts: [Entity; 5],
    chevron: Entity,
}

/// A text with a 1 px ink outline: a parent plus five `Text2d` children (4 outline + face).
struct Floater {
    root: Entity,
    texts: [Entity; 5],
    /// Cells, y down; `None` for screen-anchored callouts.
    anchor: Option<Vec2>,
    age: f32,
    max: f32,
    /// Damage number: (artificer, running total, seconds since the last hit merged in).
    number: Option<(ArtificerId, u32, f32)>,
    pop: f32,
    base_scale: f32,
    vel_x: f32,
    self_hit: bool,
    ko: bool,
}

#[derive(Default)]
struct TurnStats {
    caster: Option<ArtificerId>,
    kinds: u8,
    shocked: u64,
    damage: u32,
    kos: u8,
    shown: u8,
    last_cast_ultimate: bool,
    last_cast_color: Option<Color>,
}

const SHOWN_SELF_OWN: u8 = 1;
const SHOWN_CONDUCTED: u8 = 2;
const SHOWN_FLOOR: u8 = 4;
const SHOWN_MASTER: u8 = 8;
const SHOWN_DOUBLE_KO: u8 = 16;
const SHOWN_ULTIMATE: u8 = 32;
const SHOWN_TERRAIN: u8 = 64;

#[derive(Resource)]
struct Juice {
    tune: JuiceTuning,
    light: Lighting,
    rng: u32,
    trauma: f32,
    dir: Vec2,
    frame: u32,
    parts: Vec<Particle>,
    /// Ring-buffer cursor once `parts` is full.
    next: usize,
    sweeps: crate::spell_fx::Sweeps,
    rings: Vec<Ring>,
    ring_next: usize,
    core_flashes: Vec<CoreFlash>,
    core_next: usize,
    scorches: Vec<ScorchDecal>,
    scorch_next: usize,
    preview: ShotPreview,
    flashes: Vec<Flash>,
    flash_next: usize,
    /// Decaying full-screen impact flash & dynamic bloom/exposure spike.
    impact_flash_rgb: Vec3,
    impact_bloom: f32,
    impact_exposure: f32,
    /// Rolling blast chain counter & window timer for escalating shake/slow-mo.
    chain_blasts: u32,
    chain_timer: f32,
    /// Short cooldown preventing rapid chain pops from stutter-freezing repeatedly.
    hitstop_cooldown: f32,
    /// Cooldown preventing sustained chains from staying locked in slow-mo.
    slomo_cooldown: f32,
    floaters: Vec<Floater>,
    damage: damage::Labels,
    turn: TurnStats,
    /// Last spell cast per artificer id (projectile colour).
    spell_of: [u8; 64],
    /// Projectile positions last frame (trails).
    trail: Vec<(sim::BodyId, Vec2)>,
    /// (artificer, grounded, pos) as of last frame, for FLOOR GONE!.
    last: Vec<(ArtificerId, bool, Px)>,
    /// Artificers under a blast that were standing: (artificer, seconds left to fall).
    floor_watch: Vec<(ArtificerId, f32)>,
    retreat: Option<Floater>,
    blocks: [bool; 256],
    tones: Vec<[Color; 3]>,
    seat_colors: Vec<Color>,
    /// Last synced color-blind mode (`0..=3`) for `seat_colors`.
    colorblind_mode: u8,
    /// Incandescent fireball ramp: white-hot core prepended onto `tune.ember_ramp`.
    ramp: Vec<Color>,
    body_font: Handle<Font>,
    head_font: Handle<Font>,
    /// The UI view's `hud.toast.callout` shows callouts; no world-space banner.
    hud_callouts: bool,
    /// Pixels per cell the number fonts were sized for.
    font_ppc: f32,
    /// Procedural `7×5` pixel-art downward chevron (`▼`) with 1 px ink outline.
    you_chevron: Handle<Image>,
    /// Live `▼ YOU` markers above living local artificer(s).
    you_markers: Vec<YouMarker>,
    /// Lives on their way from a leader to whoever took them.
    taken: Vec<leader::Taken>,
    /// Last seen `Actors::match_generation` (for tick-0 concentric ring pulse).
    last_match_gen: u64,
    /// Procedural `36×36` pixel ring (radius 16 CSS px) for the slingshot cancel deadzone (§3.3).
    slingshot_ring_img: Handle<Image>,
    slingshot_ring: Option<Entity>,
    slingshot_cancel: Option<Floater>,
    aim_readout: Option<Floater>,
}

impl Juice {
    /// Do not let effects from a later tick survive a rewind or a match
    /// change. Keep the pools' capacity, fonts, input widgets and settings.
    fn clear_world_effects(&mut self, mut remove: impl FnMut(Entity)) {
        self.damage.clear(&mut remove);
        self.drop_taken_lives(&mut remove);
        for f in self.floaters.drain(..) {
            remove(f.root);
        }
        if let Some(f) = self.retreat.take() {
            remove(f.root);
        }
        for marker in self.you_markers.drain(..) {
            remove(marker.root);
        }
        self.parts.clear();
        self.next = 0;
        self.trail.clear();
        self.sweeps.clear();
        self.rings.clear();
        self.ring_next = 0;
        self.core_flashes.clear();
        self.core_next = 0;
        self.scorches.clear();
        self.scorch_next = 0;
        self.flashes.clear();
        self.flash_next = 0;
        self.turn = TurnStats::default();
        self.spell_of.fill(0);
        self.last.clear();
        self.floor_watch.clear();
        self.trauma = 0.0;
        self.dir = Vec2::ZERO;
        self.impact_flash_rgb = Vec3::ZERO;
        self.impact_exposure = 0.0;
        self.impact_bloom = 0.0;
        self.hitstop_cooldown = 0.0;
        self.slomo_cooldown = 0.0;
        self.chain_timer = 0.0;
        self.chain_blasts = 0;
    }

    fn rand(&mut self) -> f32 {
        // xorshift32: presentation-only noise.
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    fn spread(&mut self) -> f32 {
        self.rand() * 2.0 - 1.0
    }

    fn kick(&mut self, amount: f32, from: Option<Vec2>, center: Vec2) {
        self.trauma = (self.trauma + amount).min(1.0);
        if let Some(f) = from {
            let d = center - f;
            if d.length_squared() > 1.0 {
                // Screen space is y up; cells are y down.
                self.dir = Vec2::new(d.x, -d.y).normalize();
            }
        }
    }

    fn kick_blast(&mut self, amount: f32, chain_count: u32, from: Option<Vec2>, center: Vec2) {
        let scale = blast_chain_shake_scale(chain_count);
        let cap = blast_chain_trauma_cap(chain_count);
        if self.trauma < cap {
            self.trauma = (self.trauma + amount * scale).min(cap);
        }
        if let Some(f) = from {
            let d = center - f;
            if d.length_squared() > 1.0 {
                // Screen space is y up; cells are y down.
                self.dir = Vec2::new(d.x, -d.y).normalize();
            }
        }
    }

    fn particle_cap(&self) -> usize {
        let raw = usize::from(self.tune.particle_cap).max(16);
        if raw >= 256 {
            (raw * 3).min(MAX_PARTICLE_CAP)
        } else {
            raw
        }
    }

    fn push(&mut self, p: Particle) {
        let cap = self.particle_cap();
        if self.parts.len() < cap {
            self.parts.push(p);
        } else {
            let i = self.next % cap;
            self.parts[i] = p;
            self.next = i + 1;
        }
    }

    fn push_scorch(&mut self, decal: ScorchDecal) {
        // Merge overlapping chain-blast scorches instead of stacking opaque soot blobs in mid-air.
        let merge_r = decal.size * 0.50;
        if let Some(existing) = self
            .scorches
            .iter_mut()
            .find(|s| (s.cell - decal.cell).length() < merge_r)
        {
            existing.size = existing.size.max(decal.size);
            existing.age = 0.0;
            return;
        }
        if self.scorches.len() < MAX_SCORCHES {
            self.scorches.push(decal);
        } else {
            let i = self.scorch_next % MAX_SCORCHES;
            self.scorches[i] = decal;
            self.scorch_next = i + 1;
        }
    }

    fn push_ring(&mut self, ring: Ring) {
        if self.rings.len() < MAX_RINGS {
            self.rings.push(ring);
        } else {
            let i = self.ring_next % MAX_RINGS;
            self.rings[i] = ring;
            self.ring_next = i + 1;
        }
    }

    fn push_core_flash(&mut self, cf: CoreFlash) {
        if self.core_flashes.len() < MAX_CORE_FLASHES {
            self.core_flashes.push(cf);
        } else {
            let i = self.core_next % MAX_CORE_FLASHES;
            self.core_flashes[i] = cf;
            self.core_next = i + 1;
        }
    }

    fn spike_impact(&mut self, rgb: Vec3, bloom: f32, exposure: f32, reduced: bool) {
        let clamped = clamp_post_impact(
            self.impact_flash_rgb + rgb,
            self.impact_bloom.max(bloom) + bloom * 0.25,
            self.impact_exposure.max(exposure) + exposure * 0.25,
            reduced,
        );
        self.impact_flash_rgb = clamped.flash_rgb;
        self.impact_bloom = clamped.bloom_boost;
        self.impact_exposure = clamped.exposure_boost;
    }

    #[allow(clippy::too_many_arguments)]
    fn burst(
        &mut self,
        at: Vec2,
        n: usize,
        speed: (f32, f32),
        up: f32,
        life: (f32, f32),
        colors: &[Color],
        glow: bool,
        gravity: f32,
    ) {
        self.burst_sized(
            at,
            n,
            speed,
            up,
            life,
            colors,
            glow,
            gravity,
            (1.0, 1.0),
            1.5,
            0.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn burst_sized(
        &mut self,
        at: Vec2,
        n: usize,
        speed: (f32, f32),
        up: f32,
        life: (f32, f32),
        colors: &[Color],
        glow: bool,
        gravity: f32,
        size: (f32, f32),
        drag: f32,
        sway: f32,
    ) {
        for i in 0..n {
            let a = self.rand() * std::f32::consts::TAU;
            let s = speed.0 + (speed.1 - speed.0) * self.rand();
            let l = life.0 + (life.1 - life.0) * self.rand();
            let color = colors[i % colors.len().max(1)];
            let jitter = Vec2::new(self.spread(), self.spread());
            self.push(Particle {
                pos: at + jitter,
                vel: Vec2::new(a.cos(), a.sin() - up) * s,
                life: l,
                max: l,
                color,
                ramp: false,
                glow,
                gravity,
                resting: false,
                size_from: size.0,
                size_to: size.1,
                drag,
                sway,
            });
        }
    }

    fn material_tones(&self, mat: u8) -> [Color; 3] {
        self.tones
            .get(usize::from(mat))
            .copied()
            .unwrap_or([Color::srgb(0.3, 0.3, 0.3); 3])
    }

    fn number_color(&self, key: &str) -> Color {
        self.tune
            .number_colors
            .iter()
            .find(|(k, _)| k == key)
            .map_or(color_of(BONE), |(_, c)| color_of(c))
    }

    fn flash_secs(
        &mut self,
        cell: Vec2,
        color: Vec3,
        strength: f32,
        radius: f32,
        secs: f32,
        reduced: bool,
    ) {
        let s = if reduced {
            strength.min(self.light.reduced_flash_max)
        } else {
            strength
        };
        let secs = secs.max(1.0 / 60.0);
        let flash = Flash {
            cell,
            color: color * s,
            radius,
            life: secs,
            max: secs,
        };
        if self.flashes.len() < MAX_FLASHES {
            self.flashes.push(flash);
        } else {
            let i = self.flash_next % MAX_FLASHES;
            self.flashes[i] = flash;
            self.flash_next = i + 1;
        }
    }
}

pub struct JuicePlugin;

/// How busy the effect layers are, for the playtest perf inspector (`lifecycle.rs`): live
/// particles + shockwave-ring pixels, and blasts/Ultimate blasts seen so far (monotonic counters,
/// so a reader takes deltas).
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct FxLoad {
    pub particles: u32,
    pub blasts: u32,
    pub ultimate_blasts: u32,
}

impl Plugin for JuicePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Callout>()
            .init_resource::<PresentationTimeScale>()
            .init_resource::<FxLoad>()
            .init_resource::<hover::HoverGauges>()
            .init_resource::<crate::spell_fx::discharge::Discharges>()
            .add_systems(
                Update,
                crate::spell_fx::discharge::update.in_set(GameSet::Camera),
            );
        let fx = app.world().resource::<Config>().fx;
        if !(fx.juice || fx.shake > 0.0 || fx.hitstop || fx.light) {
            return;
        }
        app.add_systems(Startup, setup).add_systems(
            Update,
            (
                events,
                hover::track,
                // The damage numbers make way for its words.
                leader::track,
                simulate,
                damage::draw,
                aim_arc,
                shake,
            )
                .chain()
                .in_set(GameSet::Sprites),
        );
    }
}

fn color_of(c: &str) -> Color {
    let [r, g, b] = hex(c);
    Color::srgb_u8(r, g, b)
}

fn linear(c: Color) -> Vec3 {
    c.to_linear().to_vec3()
}

fn setup(
    mut commands: Commands,
    data: Res<GameData>,
    fonts: Res<crate::fonts::Fonts>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<ColorMaterial>>,
    hud: Option<Res<HudOwnsCallouts>>,
) {
    let core_flash_img = images.add(core_flash_image());
    let scorch_img = images.add(scorch_decal_image());
    let glass_img = images.add(crate::spell_fx::glass::image());
    let mut layer = |tex: Option<Handle<Image>>, z: f32| {
        QuadBatch::spawn(&mut commands, &mut meshes, &mut mats, tex, z)
    };
    let batches = FxBatches {
        parts: layer(None, Z_PARTICLE),
        tips: layer(Some(glass_img), Z_TIP),
        dye: layer(None, Z_DYE),
        core: layer(Some(core_flash_img), Z_CORE_FLASH),
        scorch: layer(Some(scorch_img), Z_SCORCH),
        arc: layer(None, Z_ARC),
    };
    commands.insert_resource(batches);
    let r = &data.present.render;
    let mut tones = vec![[Color::BLACK; 3]; 256];
    for m in &data.set.materials {
        let p = &m.render.palette;
        let pick = |i: usize| color_of(p.get(i).or(p.last()).map_or("#444444", |s| s.as_str()));
        tones[usize::from(m.id)] = [pick(0), pick(1), pick(2)];
    }
    let tune = r.juice.clone().unwrap_or_else(default_juice);
    let mut ramp = vec![color_of("#FFF9E0")];
    ramp.extend(tune.ember_ramp.iter().map(|c| color_of(c)));
    commands.insert_resource(Juice {
        tune,
        light: lighting(r),
        rng: 0x9E37_79B9,
        trauma: 0.0,
        dir: Vec2::Y,
        frame: 0,
        parts: Vec::new(),
        next: 0,
        sweeps: Default::default(),
        rings: Vec::new(),
        ring_next: 0,
        core_flashes: Vec::new(),
        core_next: 0,
        scorches: Vec::new(),
        scorch_next: 0,
        preview: ShotPreview::default(),
        flashes: Vec::new(),
        flash_next: 0,
        impact_flash_rgb: Vec3::ZERO,
        impact_bloom: 0.0,
        impact_exposure: 0.0,
        chain_blasts: 0,
        chain_timer: 0.0,
        hitstop_cooldown: 0.0,
        slomo_cooldown: 0.0,
        floaters: Vec::new(),
        damage: default(),
        turn: TurnStats::default(),
        spell_of: [0; 64],
        trail: Vec::new(),
        last: Vec::new(),
        floor_watch: Vec::new(),
        retreat: None,
        blocks: rain_blockers(&data.set),
        tones,
        seat_colors: r.player_colors.iter().map(|c| color_of(c)).collect(),
        colorblind_mode: 0,
        ramp,
        body_font: fonts.body.clone(),
        head_font: fonts.head.clone(),
        hud_callouts: hud.is_some(),
        font_ppc: 0.0,
        you_chevron: images.add(you_chevron_image()),
        you_markers: Vec::new(),
        taken: Vec::new(),
        last_match_gen: 0,
        slingshot_ring_img: images.add(slingshot_ring_image()),
        slingshot_ring: None,
        slingshot_cancel: None,
        aim_readout: None,
    });
}

/// Builds a `24×24` ragged pixel-art radial starburst/fireball core image (tinted at draw time).
fn core_flash_image() -> Image {
    const D: usize = 24;
    let c = (D as f32 - 1.0) * 0.5;
    let r = c;
    let mut px = Vec::with_capacity(D * D * 4);
    for y in 0..D {
        for x in 0..D {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let dist = dx.hypot(dy) / r;
            let ang = dy.atan2(dx);
            // Crisp 8-point starburst lobe modulation so muzzle flares and blast cores look punchy.
            let lobe = 0.86 + 0.14 * (ang * 8.0).cos();
            let d = (dist / lobe).min(1.0);
            let a = if d < 0.45 {
                255
            } else {
                let fall = (1.0 - (d - 0.45) / 0.55).powf(1.5);
                (fall * 255.0).round().clamp(0.0, 255.0) as u8
            };
            px.extend_from_slice(&[255, 255, 255, a]);
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: D as u32,
            height: D as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Builds a `32×32` ragged pixel-art scorch/crater char ring decal (tinted at draw time).
fn scorch_decal_image() -> Image {
    const D: usize = 32;
    let c = (D as f32 - 1.0) * 0.5;
    let r = c;
    let mut px = Vec::with_capacity(D * D * 4);
    for y in 0..D {
        for x in 0..D {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let dist = dx.hypot(dy) / r;
            let ang = dy.atan2(dx);
            // Deterministic pixel-art jagged soot ring strongest around crater rim (0.45..0.92).
            let h = ((x as u32 * 73856093) ^ (y as u32 * 19349663)) & 255;
            let jitter = (h as f32 / 255.0 - 0.5) * 0.18 + 0.10 * (ang * 7.0).sin();
            let d = dist + jitter;
            let alpha = if d > 0.98 {
                0.0
            } else if d > 0.52 {
                // Dark charred rim halo.
                let rim = 1.0 - ((d - 0.72).abs() / 0.26).min(1.0);
                0.35 + 0.65 * rim
            } else {
                // Lighter soot smudge across inner blast zone.
                0.28 * (0.6 + 0.4 * (d / 0.52))
            };
            let a = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            px.extend_from_slice(&[255, 255, 255, a]);
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: D as u32,
            height: D as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Builds a crisp `36×36` pixel circle of radius 16 CSS px with a 1 px `#090A0F` ink outline
/// (mobile spec §3.3 cancel deadzone ring). White ring pixels are tinted at draw time.
fn slingshot_ring_image() -> Image {
    const DIM: usize = 36;
    const CENTER: f32 = (DIM as f32 - 1.0) * 0.5;
    let [ir, ig, ib] = hex(INK);
    let ink = [ir, ig, ib, 220];
    let fill = [255, 255, 255, 255];
    let clear = [0, 0, 0, 0];
    let mut px = Vec::with_capacity(DIM * DIM * 4);
    for y in 0..DIM {
        for x in 0..DIM {
            let d = Vec2::new(x as f32 - CENTER, y as f32 - CENTER).length();
            let c = if (d - 16.0).abs() <= 0.85 {
                fill
            } else if (d - 16.0).abs() <= 1.85 {
                ink
            } else {
                clear
            };
            px.extend_from_slice(&c);
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: DIM as u32,
            height: DIM as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Builds a crisp `7×5` pixel-art downward triangle chevron (`▼`) inside a `1 px #090A0F` ink
/// outline. White fill is tinted to `player_color` at draw time.
fn you_chevron_image() -> Image {
    let [ir, ig, ib] = hex(INK);
    let ink = [ir, ig, ib, 255];
    let fill = [255, 255, 255, 255];
    let clear = [0, 0, 0, 0];
    #[rustfmt::skip]
    let grid: [[[u8; 4]; 7]; 5] = [
        [ink,   ink,   ink,   ink,   ink,   ink,   ink  ],
        [ink,   fill,  fill,  fill,  fill,  fill,  ink  ],
        [clear, ink,   fill,  fill,  fill,  ink,   clear],
        [clear, clear, ink,   fill,  ink,   clear, clear],
        [clear, clear, clear, ink,   clear, clear, clear],
    ];
    let mut px = Vec::with_capacity(7 * 5 * 4);
    for row in grid {
        for c in row {
            px.extend_from_slice(&c);
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: 7,
            height: 5,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

fn spawn_you_marker(
    commands: &mut Commands,
    artificer: ArtificerId,
    font: &Handle<Font>,
    chevron_img: &Handle<Image>,
    size: f32,
    color: Color,
    outline: f32,
) -> YouMarker {
    let root = commands
        .spawn((
            Transform::from_xyz(0.0, 0.0, Z_TEXT),
            Visibility::Hidden,
            RenderLayers::layer(SCREEN_LAYER),
        ))
        .id();
    let text_group = commands
        .spawn((
            Transform::from_xyz(0.0, 0.0, 0.0),
            Visibility::Inherited,
            RenderLayers::layer(SCREEN_LAYER),
            ChildOf(root),
        ))
        .id();
    let offs = [
        Vec2::new(-outline, 0.0),
        Vec2::new(outline, 0.0),
        Vec2::new(0.0, -outline),
        Vec2::new(0.0, outline),
        Vec2::ZERO,
    ];
    let texts = offs.map(|o| {
        let face = o == Vec2::ZERO;
        commands
            .spawn((
                Text2d::new("YOU"),
                TextFont::from_font_size(size).with_font(font.clone()),
                TextColor(if face { color } else { color_of(INK) }),
                Anchor::CENTER,
                Transform::from_xyz(o.x, o.y, if face { 0.1 } else { 0.0 }),
                RenderLayers::layer(SCREEN_LAYER),
                ChildOf(text_group),
            ))
            .id()
    });
    let chevron = commands
        .spawn((
            Sprite {
                image: chevron_img.clone(),
                color,
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, 0.05),
            Visibility::Inherited,
            RenderLayers::layer(SCREEN_LAYER),
            ChildOf(root),
        ))
        .id();
    YouMarker {
        artificer,
        root,
        text_group,
        texts,
        chevron,
    }
}

fn px(p: Px) -> Vec2 {
    Vec2::new(p.x as f32, p.y as f32)
}

fn kind_key(k: DamageKind) -> &'static str {
    match k {
        DamageKind::Impact => "Impact",
        DamageKind::Blast => "Blast",
        DamageKind::Burn => "Burn",
        DamageKind::Corrode => "Corrode",
        DamageKind::Shock => "Shock",
        DamageKind::Choke => "Choke",
    }
}

fn kind_bit(k: DamageKind) -> u8 {
    1 << (k as u8)
}

/// Spell-tip cell of an artificer: hand pivot 1.5 px above the hitbox centre, staff 10 px along `dir`
/// (world space, y up), as `sprites.rs` draws it.
fn focus_tip(w: &ArtificerView, dir: Vec2) -> Vec2 {
    px(w.pos) + Vec2::new(0.0, -1.5) + Vec2::new(dir.x, -dir.y) * 10.0
}

/// Spawns an outlined text: four ink copies offset by `outline` px, then the face.
pub(crate) fn spawn_text(
    commands: &mut Commands,
    text: &str,
    font: &Handle<Font>,
    size: f32,
    color: Color,
    outline: f32,
) -> (Entity, [Entity; 5]) {
    let root = commands
        .spawn((
            Transform::from_xyz(0.0, 0.0, Z_TEXT),
            Visibility::Hidden,
            RenderLayers::layer(SCREEN_LAYER),
        ))
        .id();
    let offs = [
        Vec2::new(-outline, 0.0),
        Vec2::new(outline, 0.0),
        Vec2::new(0.0, -outline),
        Vec2::new(0.0, outline),
        Vec2::ZERO,
    ];
    let texts = offs.map(|o| {
        let face = o == Vec2::ZERO;
        commands
            .spawn((
                Text2d::new(text),
                TextLayout::justify(Justify::Center),
                TextFont::from_font_size(size).with_font(font.clone()),
                TextColor(if face { color } else { color_of(INK) }),
                Anchor::CENTER,
                Transform::from_xyz(o.x, o.y, if face { 0.1 } else { 0.0 }),
                RenderLayers::layer(SCREEN_LAYER),
                ChildOf(root),
            ))
            .id()
    });
    (root, texts)
}

type TextQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Text2d,
        &'static mut TextColor,
        &'static mut TextFont,
    ),
>;

fn set_text(texts: &mut TextQuery, f: &Floater, s: &str) {
    for e in f.texts {
        if let Ok((mut t, _, _)) = texts.get_mut(e)
            && t.0 != s
        {
            t.0 = s.to_string();
        }
    }
}

fn callout(
    commands: &mut Commands,
    j: &mut Juice,
    out: &mut MessageWriter<Callout>,
    text: &'static str,
    at: Vec2,
    self_inflicted: bool,
) {
    out.write(Callout {
        text,
        at,
        self_inflicted,
    });
    if j.hud_callouts {
        return;
    }
    let color = color_of(if self_inflicted {
        &j.tune.callout_colors.1
    } else {
        &j.tune.callout_colors.0
    });
    let size = f32::from(j.tune.callout_px);
    let font = j.head_font.clone();
    let (root, texts) = spawn_text(commands, text, &font, size, color, 2.0);
    j.floaters.push(Floater {
        root,
        texts,
        anchor: None,
        age: 0.0,
        max: f32::from(j.tune.callout_ms) / 1000.0,
        number: None,
        pop: 1.0,
        base_scale: 1.0,
        vel_x: 0.0,
        self_hit: false,
        ko: false,
    });
}

/// Converts a sim binary angle (`0` = +X, `16384` = +Y world up) into a unit direction vector.
fn aim_vec(aim: sim::Angle) -> Vec2 {
    Vec2::from_angle(f32::from(aim) / 65536.0 * std::f32::consts::TAU)
}

#[allow(clippy::too_many_arguments)]
fn events(
    mut commands: Commands,
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    data: Res<GameData>,
    mut clock: ResMut<SimClock>,
    actors: Res<Actors>,
    source: Res<WorldSource>,
    rig: Res<CameraRig>,
    mut cam_kick: ResMut<CameraKick>,
    mut time_scale: ResMut<PresentationTimeScale>,
    mut juice: ResMut<Juice>,
    mut texts: TextQuery,
    mut out: MessageWriter<Callout>,
    mut load: ResMut<FxLoad>,
) {
    let fx = cfg.fx;
    let raw_dt = time.delta_secs().min(0.05);
    let center_cell = {
        let (w, h) = actors.size;
        Vec2::new(
            rig.center.x + f32::from(w) / 2.0,
            f32::from(h) / 2.0 - rig.center.y,
        )
    };
    let j = &mut *juice;
    j.hitstop_cooldown = (j.hitstop_cooldown - raw_dt).max(0.0);
    j.slomo_cooldown = (j.slomo_cooldown - raw_dt).max(0.0);
    let mut frame_explosions: u32 = 0;
    if j.chain_timer > 0.0 {
        j.chain_timer = (j.chain_timer - raw_dt).max(0.0);
        if j.chain_timer == 0.0 {
            j.chain_blasts = 0;
        }
    }
    let wiz = |id: ArtificerId| actors.artificers.iter().find(|w| w.id == id);
    let (heavy_ms, ko_ms) = j.tune.hitstop_ms;
    let mut hold_ms: u8 = 0;
    let mut urgent_hold = false;
    let mut frame_damage: u32 = 0;
    let mut frame_hit: u64 = 0;
    let ember0 = j.ramp.first().copied().unwrap_or(Color::WHITE);
    let seat_color = |seat: usize, cols: &[Color]| {
        cols.get(seat % cols.len().max(1))
            .copied()
            .unwrap_or(Color::WHITE)
    };
    let mut pulsed: Vec<ArtificerId> = Vec::new();
    // Pre-scan KOs in this frame so fatal damage numbers pop with a lethal KO callout style.
    let mut ko_victims: Vec<ArtificerId> = Vec::new();
    for e in &clock.frame_events {
        if let SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. } = *e {
            ko_victims.push(artificer);
        }
    }
    // Where an Artificer is drawn. A page that froze may show a knockout after the victim has
    // dropped back in somewhere else: that belongs to where they fell, not to the new body.
    let body_at = |id: ArtificerId, at: sim::Px| {
        wiz(id)
            .filter(|w| !(w.alive && ko_victims.contains(&id)))
            .map_or(px(at), |w| px(w.pos))
    };
    // Tick-0 match start concentric ring pulse on the local artificer (even if opponent moves first).
    if actors.match_generation != j.last_match_gen {
        j.last_match_gen = actors.match_generation;
        j.clear_world_effects(|root| {
            commands.entity(root).despawn();
        });
        *time_scale = PresentationTimeScale::default();
        *cam_kick = CameraKick::default();
        clock.hold = 0.0;
        if fx.juice
            && let Some(local_seat) = actors.local_seat
        {
            for w in actors
                .artificers
                .iter()
                .filter(|w| w.alive && w.seat == Some(local_seat))
            {
                let c = seat_color(usize::from(local_seat.0), &j.seat_colors);
                j.push_ring(Ring {
                    cell: px(w.pos),
                    from: TURN_PULSE_FROM_PX,
                    to: TURN_PULSE_TO_PX,
                    age: 0.0,
                    max: TURN_PULSE_S,
                    color: c,
                    alpha_from: 0.9,
                    alpha_to: 0.0,
                    thickness: 1.0,
                    ease_out: false,
                    follow: Some(w.id),
                });
                pulsed.push(w.id);
            }
        }
    }
    for (_, tick) in &clock.frame_ticks {
        j.sweeps.observe(
            tick,
            &data.tables,
            |id| source.line_flash(id),
            |id, slot| {
                actors
                    .book_for(wiz(id)?, &data.tables.default_spellbook)
                    .slot(slot)
                    .map(|(spell, _)| spell)
            },
        );
    }
    let mut jets = Vec::new();
    source.for_each_emitter(|tip| jets.push(tip));
    j.sweeps.dye.step(
        source.cells(),
        source.size(),
        &data.tables,
        clock.frame_ticks.len() as u32,
        jets.into_iter(),
    );
    let slow_mo_enabled = fx.hitstop && !fx.reduced_flash;
    for e in &clock.frame_events {
        match *e {
            SimEvent::TurnBegan { seat, artificer } => {
                j.turn = TurnStats::default();
                if fx.juice
                    && actors.local_seat == Some(seat)
                    && !pulsed.contains(&artificer)
                    && let Some(w) = wiz(artificer).filter(|w| w.alive)
                {
                    let c = seat_color(usize::from(seat.0), &j.seat_colors);
                    j.push_ring(Ring {
                        cell: px(w.pos),
                        from: TURN_PULSE_FROM_PX,
                        to: TURN_PULSE_TO_PX,
                        age: 0.0,
                        max: TURN_PULSE_S,
                        color: c,
                        alpha_from: 0.9,
                        alpha_to: 0.0,
                        thickness: 1.0,
                        ease_out: false,
                        follow: Some(w.id),
                    });
                    pulsed.push(w.id);
                }
            }
            SimEvent::Cast {
                artificer,
                slot,
                aim,
                ..
            } => {
                let is_ult = actors.ultimate_cast(artificer, slot, &data.tables);
                j.turn.caster = Some(artificer);
                j.turn.last_cast_ultimate = is_ult;
                j.spell_of[usize::from(artificer.0 % 64)] = slot;
                if let Some(w) = wiz(artificer) {
                    let el = actors.spell_element(w, slot, &data.tables);
                    let c = el.tip_color();
                    let core = Color::srgb_u8(el.core[0], el.core[1], el.core[2]);
                    j.turn.last_cast_color = Some(c);
                    let aim_dir = aim_vec(aim);
                    let tip = focus_tip(w, aim_dir);
                    let fwd = Vec2::new(aim_dir.x, -aim_dir.y);
                    if fx.juice {
                        // BIG directional muzzle flare cone + radial core burst.
                        let cone_n = if is_ult { 48 } else { 24 };
                        for i in 0..cone_n {
                            let spread = j.spread() * if is_ult { 0.85 } else { 0.60 };
                            let dir = Vec2::from_angle(spread).rotate(fwd);
                            let spd = if is_ult {
                                55.0 + j.rand() * 145.0
                            } else {
                                36.0 + j.rand() * 98.0
                            };
                            let l = if is_ult {
                                0.28 + j.rand() * 0.42
                            } else {
                                0.18 + j.rand() * 0.28
                            };
                            let col = match i % 3 {
                                0 => Color::WHITE,
                                1 => core,
                                _ => {
                                    if is_ult {
                                        color_of(GOLD_HOT)
                                    } else {
                                        c
                                    }
                                }
                            };
                            let jit = Vec2::new(j.spread(), j.spread()) * 1.5;
                            j.push(Particle {
                                pos: tip + jit,
                                vel: dir * spd,
                                life: l,
                                max: l,
                                color: col,
                                ramp: false,
                                glow: true,
                                gravity: 35.0,
                                resting: false,
                                size_from: if is_ult { 3.2 } else { 2.4 },
                                size_to: 0.8,
                                drag: 2.0,
                                sway: 0.0,
                            });
                        }
                        // Instant muzzle starburst flash sprite at staff tip.
                        let flash_rot = j.rand() * std::f32::consts::TAU;
                        j.push_core_flash(CoreFlash {
                            cell: tip,
                            size_from: if is_ult { 22.0 } else { 13.0 },
                            size_to: if is_ult { 44.0 } else { 24.0 },
                            age: 0.0,
                            max: if is_ult { 0.19 } else { 0.125 },
                            color_hot: Color::WHITE,
                            color_cool: if is_ult { color_of(GOLD_HOT) } else { c },
                            rot: flash_rot,
                        });
                        // Chunky expanding cast flare ring at staff tip.
                        j.push_ring(Ring {
                            cell: tip,
                            from: 2.0,
                            to: if is_ult { 24.0 } else { 16.0 },
                            age: 0.0,
                            max: if is_ult { 0.20 } else { 0.14 },
                            color: core,
                            alpha_from: 1.0,
                            alpha_to: 0.0,
                            thickness: if is_ult { 3.2 } else { 2.4 },
                            ease_out: true,
                            follow: None,
                        });
                        if is_ult {
                            // Extra golden-crimson Ultimate burst + TRIPLE runic shockwaves.
                            let ult_cols =
                                [Color::WHITE, color_of(GOLD_HOT), color_of(CRIMSON_HOT), c];
                            j.burst_sized(
                                px(w.pos),
                                42,
                                (50.0, 155.0),
                                0.40,
                                (0.45, 0.95),
                                &ult_cols,
                                true,
                                55.0,
                                (3.2, 1.0),
                                1.5,
                                8.0,
                            );
                            j.push_ring(Ring {
                                cell: px(w.pos),
                                from: 4.0,
                                to: 42.0,
                                age: 0.0,
                                max: 0.28,
                                color: color_of(GOLD_HOT),
                                alpha_from: 1.0,
                                alpha_to: 0.0,
                                thickness: 3.6,
                                ease_out: true,
                                follow: None,
                            });
                            j.push_ring(Ring {
                                cell: px(w.pos),
                                from: 2.0,
                                to: 30.0,
                                age: 0.0,
                                max: 0.22,
                                color: color_of(CRIMSON_HOT),
                                alpha_from: 0.98,
                                alpha_to: 0.0,
                                thickness: 2.8,
                                ease_out: true,
                                follow: None,
                            });
                            j.push_ring(Ring {
                                cell: px(w.pos),
                                from: 8.0,
                                to: 54.0,
                                age: 0.0,
                                max: 0.36,
                                color: Color::WHITE,
                                alpha_from: 0.72,
                                alpha_to: 0.0,
                                thickness: 2.2,
                                ease_out: true,
                                follow: None,
                            });
                            if j.turn.shown & SHOWN_ULTIMATE == 0 {
                                j.turn.shown |= SHOWN_ULTIMATE;
                                callout(&mut commands, j, &mut out, "ULTIMATE!", px(w.pos), false);
                            }
                        }
                    }
                    if fx.light {
                        let flash_col = if is_ult {
                            Vec3::new(1.0, 0.72, 0.28)
                        } else {
                            linear(c) * 0.7 + Vec3::splat(0.3)
                        };
                        j.flash_secs(
                            tip,
                            flash_col,
                            if is_ult { 4.5 } else { 2.8 },
                            if is_ult { 68.0 } else { 36.0 },
                            if is_ult { 0.25 } else { 0.14 },
                            fx.reduced_flash,
                        );
                    }
                    if is_ult {
                        j.spike_impact(Vec3::new(0.26, 0.16, 0.06), 1.45, 0.62, fx.reduced_flash);
                        j.kick(0.75, Some(tip), center_cell);
                        cam_kick.impulse(-aim_dir, 9.5, fx.shake, fx.reduced_flash);
                        hold_ms = hold_ms.max(if fx.reduced_flash { 28 } else { 52 });
                        urgent_hold = true;
                    } else {
                        // Punchy cast bloom micro-pulse & recoil kick on every standard cast.
                        j.spike_impact(Vec3::new(0.05, 0.03, 0.01), 0.35, 0.14, fx.reduced_flash);
                        j.kick(0.16, Some(tip), center_cell);
                        cam_kick.impulse(-aim_dir, 2.2, fx.shake, fx.reduced_flash);
                    }
                }
            }
            SimEvent::SwiftCast { artificer, .. } if fx.juice => {
                if let Some(w) = wiz(artificer) {
                    let at = px(w.pos);
                    let cols = [Color::WHITE, color_of(AMBER), color_of("#46E0D8")];
                    j.burst_sized(
                        at,
                        12,
                        (24.0, 65.0),
                        0.4,
                        (0.18, 0.36),
                        &cols,
                        true,
                        20.0,
                        (1.8, 0.7),
                        2.0,
                        0.0,
                    );
                    j.push_ring(Ring {
                        cell: at,
                        from: 3.0,
                        to: 16.0,
                        age: 0.0,
                        max: 0.14,
                        color: color_of("#46E0D8"),
                        alpha_from: 0.85,
                        alpha_to: 0.0,
                        thickness: 1.8,
                        ease_out: true,
                        follow: None,
                    });
                }
            }
            SimEvent::Explosion { at, radius } => {
                let at = px(at);
                let r = f32::from(radius);
                let is_ult = j.turn.last_cast_ultimate;
                j.chain_blasts = j.chain_blasts.saturating_add(1);
                j.chain_timer = CHAIN_WINDOW_S;
                let chain_n = j.chain_blasts;
                let big = radius >= 9 || is_ult || chain_n >= 3;
                let full_vfx = frame_explosions < MAX_FULL_EXPLOSIONS_PER_FRAME;
                frame_explosions = frame_explosions.saturating_add(1);
                let accent = j
                    .turn
                    .last_cast_color
                    .unwrap_or_else(|| color_of("#FF8C24"));
                if !full_vfx {
                    // Compact pulse for overflow chain blasts in the same frame so the particle
                    // ring buffer and scorch/ring pools stay lively without overwriting 2.6x/tick.
                    if fx.juice {
                        let spark_cols = [Color::WHITE, color_of(GOLD_HOT), accent];
                        j.burst_sized(
                            at,
                            4,
                            (36.0, r * 7.0 + 70.0),
                            0.45,
                            (0.24, 0.48),
                            &spark_cols,
                            true,
                            80.0,
                            (2.4, 1.0),
                            1.7,
                            0.0,
                        );
                    }
                    load.blasts = load.blasts.wrapping_add(1);
                    if is_ult {
                        load.ultimate_blasts = load.ultimate_blasts.wrapping_add(1);
                    }
                    continue;
                }
                if fx.juice {
                    // 1. MASSIVE blazing fireball sparks (white-hot → gold → crimson → dark smoke).
                    let spark_n =
                        ((42 + usize::from(radius) * 4) + if is_ult { 24 } else { 0 }).min(96);
                    for _ in 0..spark_n {
                        let a = j.rand() * std::f32::consts::TAU;
                        let s = r * 4.6 + 44.0 + j.rand() * (r * 9.5 + 105.0);
                        let l = 0.45 + j.rand() * 0.65;
                        let sz = 2.4 + j.rand() * 1.9;
                        let jit = Vec2::new(j.spread(), j.spread()) * (r * 0.35).min(6.0);
                        j.push(Particle {
                            pos: at + jit,
                            vel: Vec2::new(a.cos(), a.sin() - 0.48) * s,
                            life: l,
                            max: l,
                            color: ember0,
                            ramp: true,
                            glow: true,
                            gravity: 130.0,
                            resting: false,
                            size_from: sz,
                            size_to: 1.0,
                            drag: 1.65,
                            sway: 0.0,
                        });
                    }
                    // 2. Long-lived drifting glowing embers floating across the ruins.
                    let ember_n = (18 + usize::from(radius) * 2).min(38);
                    let ember_cols = [
                        Color::WHITE,
                        color_of(GOLD_HOT),
                        color_of("#FF8C24"),
                        color_of(CRIMSON_HOT),
                    ];
                    j.burst_sized(
                        at,
                        ember_n,
                        (24.0, r * 5.8 + 65.0),
                        0.72,
                        (1.4, 2.8),
                        &ember_cols,
                        true,
                        -18.0,
                        (2.0, 0.9),
                        1.3,
                        18.0,
                    );
                    // 3. Vivid elemental accent sparks (electric cyan, acid lime, cryo, molten, arcane).
                    let elem_n = if big { 28 } else { 18 };
                    let elem_cols = [Color::WHITE, accent, color_of(GOLD_HOT)];
                    j.burst_sized(
                        at,
                        elem_n,
                        (48.0, r * 8.2 + 90.0),
                        0.38,
                        (0.28, 0.64),
                        &elem_cols,
                        true,
                        42.0,
                        (2.6, 1.0),
                        1.9,
                        0.0,
                    );
                    // 4. Dual layered incandescent core fireball starbursts (inner white-gold + outer crimson).
                    let rot_outer = j.rand() * std::f32::consts::TAU;
                    j.push_core_flash(CoreFlash {
                        cell: at,
                        size_from: (r * 2.4 + 14.0).clamp(20.0, 56.0),
                        size_to: (r * 4.4 + 28.0).clamp(38.0, 96.0),
                        age: 0.0,
                        max: if big { 0.27 } else { 0.20 },
                        color_hot: color_of("#FF8C24"),
                        color_cool: color_of("#C92A1D"),
                        rot: rot_outer,
                    });
                    let rot_inner = j.rand() * std::f32::consts::TAU;
                    j.push_core_flash(CoreFlash {
                        cell: at,
                        size_from: (r * 1.8 + 10.0).clamp(16.0, 44.0),
                        size_to: (r * 3.3 + 20.0).clamp(30.0, 76.0),
                        age: 0.0,
                        max: if big { 0.19 } else { 0.14 },
                        color_hot: Color::WHITE,
                        color_cool: color_of(GOLD_HOT),
                        rot: rot_inner,
                    });
                    // 5. BIG multi-layered chunky expanding shockwave rings (3–4 layers!).
                    j.push_ring(Ring {
                        cell: at,
                        from: 2.0,
                        to: r * 1.65 + 12.0,
                        age: 0.0,
                        max: if big { 0.21 } else { 0.16 },
                        color: color_of("#FFF8E0"),
                        alpha_from: 1.0,
                        alpha_to: 0.0,
                        thickness: if big { 4.4 } else { 3.2 },
                        ease_out: true,
                        follow: None,
                    });
                    j.push_ring(Ring {
                        cell: at,
                        from: 4.0,
                        to: r * 2.75 + 22.0,
                        age: 0.0,
                        max: if big { 0.30 } else { 0.24 },
                        color: if is_ult { color_of(GOLD_HOT) } else { accent },
                        alpha_from: 0.96,
                        alpha_to: 0.0,
                        thickness: if big { 3.5 } else { 2.8 },
                        ease_out: true,
                        follow: None,
                    });
                    j.push_ring(Ring {
                        cell: at,
                        from: 6.0,
                        to: r * 3.6 + 28.0,
                        age: 0.0,
                        max: if big { 0.40 } else { 0.32 },
                        color: color_of(CRIMSON_HOT),
                        alpha_from: 0.72,
                        alpha_to: 0.0,
                        thickness: if big { 3.2 } else { 2.4 },
                        ease_out: true,
                        follow: None,
                    });
                    if big {
                        j.push_ring(Ring {
                            cell: at,
                            from: 10.0,
                            to: r * 4.5 + 36.0,
                            age: 0.0,
                            max: 0.48,
                            color: color_of(GOLD_HOT),
                            alpha_from: 0.55,
                            alpha_to: 0.0,
                            thickness: 2.2,
                            ease_out: true,
                            follow: None,
                        });
                    }
                    // 6. Big persistent scorch/crater impact decal at detonation site.
                    let rot_steps = (j.rand() * 4.0).floor() * std::f32::consts::FRAC_PI_2;
                    j.push_scorch(ScorchDecal {
                        cell: at,
                        size: (r * 3.1 + 12.0).clamp(22.0, 74.0),
                        age: 0.0,
                        max: 45.0,
                        rot: rot_steps,
                    });
                    // 7. Heavy flying terrain debris chunks in the tones of what ringed the blast.
                    let (w, h) = source.size();
                    let cells = source.cells();
                    for k in 0..20 {
                        let a = k as f32 / 20.0 * std::f32::consts::TAU;
                        let q = at + Vec2::new(a.cos(), a.sin()) * (r + 2.0);
                        let (x, y) = (q.x as i32, q.y as i32);
                        if x < 0 || y < 0 || x >= i32::from(w) || y >= i32::from(h) {
                            continue;
                        }
                        let m = cells[y as usize * usize::from(w) + x as usize].mat.0;
                        if m == 0 || !j.blocks[usize::from(m)] {
                            continue;
                        }
                        let tones = j.material_tones(m);
                        j.burst_sized(
                            q,
                            3,
                            (r * 3.8 + 25.0, r * 8.0 + 60.0),
                            0.95,
                            (1.2, 2.4),
                            &tones,
                            false,
                            260.0,
                            (3.2, 2.0),
                            0.65,
                            0.0,
                        );
                    }
                    // 8. BIG billowing rising smoke plumes.
                    let smoke_cols = [color_of(CHARCOAL), color_of(ASH), color_of("#664C44")];
                    let puffs = (16 + usize::from(radius) * 2).min(34);
                    j.burst_sized(
                        at,
                        puffs,
                        (12.0, 38.0),
                        1.05,
                        (1.3, 2.6),
                        &smoke_cols,
                        false,
                        -30.0,
                        (3.6, 7.6),
                        1.9,
                        10.0,
                    );
                }
                if fx.light {
                    let (lo, hi) = j.light.explosion;
                    let span = f32::from(hi.saturating_sub(lo));
                    let base_rad = f32::from(lo) + (r / 18.0).min(1.8) * span;
                    let radius_px =
                        (base_rad * if is_ult { 1.75 } else { 1.55 }).clamp(58.0, 128.0);
                    let strength = (4.2 + (r / 9.0).min(2.0)) * if is_ult { 1.35 } else { 1.0 };
                    let flash_secs = if big { 0.30 } else { 0.22 };
                    j.flash_secs(
                        at,
                        Vec3::new(1.0, 0.56, 0.18),
                        strength,
                        radius_px,
                        flash_secs,
                        fx.reduced_flash,
                    );
                }
                // BIG dynamic bloom/exposure spike + blazing warm full-screen impact flash.
                let flash_scale = (0.75 + (r / 10.0).min(1.4) * 0.65)
                    * if is_ult { 1.45 } else { 1.0 }
                    * if chain_n >= 3 { 1.3 } else { 1.0 };
                j.spike_impact(
                    Vec3::new(0.26, 0.15, 0.05) * flash_scale,
                    1.15 * flash_scale,
                    0.50 * flash_scale,
                    fx.reduced_flash,
                );
                // Nonlinear blast-scaled screen shake & directional camera kick.
                load.blasts = load.blasts.wrapping_add(1);
                if is_ult {
                    load.ultimate_blasts = load.ultimate_blasts.wrapping_add(1);
                }
                let chain_shake = blast_chain_shake_scale(chain_n);
                let trauma_kick = blast_trauma(radius, chain_n, is_ult);
                j.kick_blast(trauma_kick, chain_n, Some(at), center_cell);
                let recoil = {
                    let d = center_cell - at;
                    if d.length_squared() > 1.0 {
                        Vec2::new(d.x, -d.y).normalize()
                    } else {
                        Vec2::Y
                    }
                };
                cam_kick.impulse(
                    recoil,
                    blast_camera_kick_cells(radius, chain_n, is_ult) * chain_shake,
                    fx.shake,
                    fx.reduced_flash,
                );
                // Crisp hit-stop (rate-limited on sustained chains so chains feel punchy, not frozen).
                let blast_hs = blast_hitstop_ms(radius, chain_n, is_ult, fx.reduced_flash);
                let opening_blast = chain_n <= 2;
                if blast_hs > 0 && ((big && opening_blast) || j.hitstop_cooldown <= 0.0) {
                    hold_ms = hold_ms.max(blast_hs);
                    if big && opening_blast {
                        urgent_hold = true;
                    }
                }
                // Presentation-only slow-mo on the opening Ultimate blast or chain peak (cooldown-gated
                // so a sustained monolith chain gets one crisp beat instead of staying at 0.46x).
                if j.slomo_cooldown <= 0.0 {
                    if chain_n == 3 {
                        time_scale.trigger(0.46, 0.40, slow_mo_enabled);
                        j.slomo_cooldown = SLOMO_COOLDOWN_S;
                    } else if is_ult && radius >= 8 && opening_blast {
                        time_scale.trigger(0.48, 0.36, slow_mo_enabled);
                        j.slomo_cooldown = SLOMO_COOLDOWN_S;
                    }
                }
                // FLOOR GONE!: an artificer standing within reach of the blast's lower half.
                for &(id, grounded, p) in &j.last {
                    let d = px(p) + Vec2::new(0.0, 7.0) - at;
                    if grounded && d.length() <= r + 4.0 && d.y >= -r * 0.5 {
                        j.floor_watch.push((id, 0.6));
                    }
                }
            }
            SimEvent::Impact { at, mat, .. } => {
                let at = px(at);
                let k = (j.tune.kick_impact * 1.45).min(0.35);
                j.kick(k, Some(at), center_cell);
                let accent = j.turn.last_cast_color.unwrap_or(ember0);
                if fx.juice {
                    let tones = j.material_tones(mat.0);
                    j.burst_sized(
                        at,
                        10,
                        (22.0, 68.0),
                        0.8,
                        (0.45, 1.05),
                        &tones,
                        false,
                        230.0,
                        (2.0, 1.2),
                        0.9,
                        0.0,
                    );
                    j.burst_sized(
                        at,
                        10,
                        (30.0, 88.0),
                        0.45,
                        (0.14, 0.32),
                        &[Color::WHITE, accent, ember0],
                        true,
                        40.0,
                        (1.9, 0.8),
                        1.8,
                        0.0,
                    );
                    j.push_ring(Ring {
                        cell: at,
                        from: 2.0,
                        to: 10.0,
                        age: 0.0,
                        max: 0.11,
                        color: accent,
                        alpha_from: 0.85,
                        alpha_to: 0.0,
                        thickness: 1.6,
                        ease_out: true,
                        follow: None,
                    });
                }
                if fx.light {
                    j.flash_secs(at, linear(accent), 1.6, 22.0, 0.10, fx.reduced_flash);
                }
            }
            SimEvent::Damage {
                artificer,
                amount,
                kind,
                ticked,
                at,
                cause,
                ..
            } => {
                let heat = cause == sim::DamageCause::Storm
                    || (cause == sim::DamageCause::Tide && source.full_tide());
                // Simultaneous burn ticks are the arena, not a heavy
                // multi-hit spell. Preserve the numbers without repeatedly
                // freezing the camera or crediting the current cast.
                if !heat {
                    j.turn.kinds |= kind_bit(kind);
                    j.turn.damage += u32::from(amount);
                    frame_damage += u32::from(amount);
                    frame_hit |= 1u64 << (artificer.0 % 64);
                }
                let self_hit = !heat && j.turn.caster == Some(artificer);
                let is_ko = ko_victims.contains(&artificer)
                    && clock
                        .frame_events
                        .iter()
                        .rev()
                        .find_map(|e| match e {
                            SimEvent::Damage {
                                artificer: a,
                                ticked,
                                ..
                            } if *a == artificer => Some(!*ticked),
                            _ => None,
                        })
                        .unwrap_or(false);
                let anchor = body_at(artificer, at);
                if !heat && amount >= 20 {
                    let dmg_hs = if amount >= 35 { 48 } else { 34 };
                    hold_ms = hold_ms.max(if fx.reduced_flash {
                        dmg_hs.min(30)
                    } else {
                        dmg_hs
                    });
                    urgent_hold = true;
                }
                if fx.juice && !heat {
                    // Elemental hit-sparks burst off damaged Artificers.
                    let hit_col = crate::damage::SIGNS
                        .iter()
                        .find(|s| s.kind == kind)
                        .map_or_else(|| color_of(GOLD_HOT), |s| s.color());
                    j.burst_sized(
                        anchor,
                        if amount >= 25 { 14 } else { 7 },
                        (25.0, 75.0),
                        0.5,
                        (0.22, 0.50),
                        &[Color::WHITE, hit_col],
                        true,
                        95.0,
                        (2.0, 0.9),
                        1.6,
                        0.0,
                    );
                }
                if fx.juice || heat {
                    if !ticked {
                        let batch = f32::from(j.tune.number_batch_ms) / 1000.0;
                        let kind_col = j.number_color(kind_key(kind));
                        let base_number_secs = f32::from(j.tune.number_ms) / 1000.0 + 0.20;
                        let merged = j.floaters.iter_mut().find(|f| {
                            f.number
                                .is_some_and(|(id, _, since)| id == artificer && since < batch)
                        });
                        if let Some(f) = merged {
                            let (id, total, _) = f.number.unwrap_or((artificer, 0, 0.0));
                            let total = total + u32::from(amount);
                            f.number = Some((id, total, 0.0));
                            f.ko |= is_ko;
                            f.self_hit |= self_hit;
                            f.age = f.age.min(0.08);
                            f.pop = 1.0;
                            let big_hit = total >= 25;
                            f.base_scale = if f.ko {
                                1.82
                            } else if big_hit {
                                1.60
                            } else {
                                1.22
                            };
                            f.max = if f.ko {
                                1.55
                            } else if big_hit {
                                1.35
                            } else {
                                base_number_secs
                            };
                            let label = if f.ko {
                                format!("-{total} KO!")
                            } else if big_hit || f.self_hit {
                                format!("-{total}!")
                            } else {
                                format!("-{total}")
                            };
                            let face_col = if f.ko || f.self_hit {
                                color_of(CRIMSON_HOT)
                            } else if big_hit {
                                color_of(GOLD_HOT)
                            } else {
                                kind_col
                            };
                            if let Ok((_, mut tc, _)) = texts.get_mut(f.texts[4]) {
                                tc.0 = face_col;
                            }
                            let f: &Floater = f;
                            set_text(&mut texts, f, &label);
                        } else {
                            let total = u32::from(amount);
                            let big_hit = total >= 25;
                            let color = if is_ko || self_hit {
                                color_of(CRIMSON_HOT)
                            } else if big_hit {
                                color_of(GOLD_HOT)
                            } else {
                                j.number_color(kind_key(kind))
                            };
                            let ppc = rig.ppc.max(1.0);
                            let size = f32::from(j.tune.number_px) * ppc * 1.28;
                            let font = j.body_font.clone();
                            let label = if is_ko {
                                format!("-{total} KO!")
                            } else if big_hit || self_hit {
                                format!("-{total}!")
                            } else {
                                format!("-{total}")
                            };
                            let (root, texts) = spawn_text(
                                &mut commands,
                                &label,
                                &font,
                                size,
                                color,
                                (ppc * 1.5).max(2.0),
                            );
                            let off = j.spread() * 4.5;
                            let vx = j.spread() * 18.0 * ppc;
                            j.floaters.push(Floater {
                                root,
                                texts,
                                anchor: Some(anchor + Vec2::new(off, -14.0)),
                                age: 0.0,
                                max: if is_ko {
                                    1.55
                                } else if big_hit {
                                    1.35
                                } else {
                                    f32::from(j.tune.number_ms) / 1000.0 + 0.20
                                },
                                number: Some((artificer, total, 0.0)),
                                pop: 1.0,
                                base_scale: if is_ko {
                                    1.82
                                } else if big_hit {
                                    1.60
                                } else {
                                    1.22
                                },
                                vel_x: vx,
                                self_hit,
                                ko: is_ko,
                            });
                        }
                    }
                    if cause == sim::DamageCause::Storm {
                        continue;
                    }
                    let shown = j.turn.shown;
                    if self_hit && shown & SHOWN_SELF_OWN == 0 {
                        j.turn.shown |= SHOWN_SELF_OWN;
                        callout(&mut commands, j, &mut out, "Self-Own!", anchor, true);
                    }
                    if kind == DamageKind::Shock {
                        j.turn.shocked |= 1u64 << (artificer.0 % 64);
                        if j.turn.shocked.count_ones() >= 2 && shown & SHOWN_CONDUCTED == 0 {
                            j.turn.shown |= SHOWN_CONDUCTED;
                            callout(&mut commands, j, &mut out, "Conducted!", anchor, false);
                            hold_ms = hold_ms.max(heavy_ms.max(40));
                            urgent_hold = true;
                        }
                    }
                    // A chain: three kinds, or two environmental kinds past the threshold.
                    let env = j.turn.kinds & !kind_bit(DamageKind::Impact);
                    let chain = j.turn.kinds.count_ones() >= 3
                        || (env.count_ones() >= 2
                            && j.turn.damage >= u32::from(j.tune.masterpiece_dmg));
                    if chain && j.turn.shown & SHOWN_MASTER == 0 {
                        j.turn.shown |= SHOWN_MASTER;
                        let text = "Alchemical Masterpiece!";
                        callout(&mut commands, j, &mut out, text, anchor, false);
                        time_scale.trigger(0.48, 0.38, slow_mo_enabled);
                    }
                }
            }
            SimEvent::Knockout { artificer, at } | SimEvent::RingOut { artificer, at } => {
                let at = body_at(artificer, at);
                j.turn.kos += 1;
                if fx.juice {
                    let seat = wiz(artificer)
                        .and_then(|w| w.seat)
                        .map_or(0, |s| usize::from(s.0));
                    let c = j
                        .seat_colors
                        .get(seat % j.seat_colors.len().max(1))
                        .copied()
                        .unwrap_or(Color::WHITE);
                    let poof = [Color::WHITE, c, color_of(GOLD_HOT), color_of(BONE)];
                    j.burst_sized(
                        at,
                        36,
                        (30.0, 115.0),
                        0.6,
                        (0.6, 1.4),
                        &poof,
                        true,
                        70.0,
                        (2.6, 0.9),
                        1.4,
                        8.0,
                    );
                    j.burst_sized(
                        at,
                        14,
                        (8.0, 26.0),
                        1.0,
                        (1.0, 1.9),
                        &[color_of(CHARCOAL), color_of(ASH)],
                        false,
                        -22.0,
                        (2.8, 5.5),
                        2.0,
                        8.0,
                    );
                    j.push_core_flash(CoreFlash {
                        cell: at,
                        size_from: 18.0,
                        size_to: 46.0,
                        age: 0.0,
                        max: 0.17,
                        color_hot: Color::WHITE,
                        color_cool: c,
                        rot: 0.0,
                    });
                    j.push_ring(Ring {
                        cell: at,
                        from: 4.0,
                        to: 36.0,
                        age: 0.0,
                        max: 0.24,
                        color: Color::WHITE,
                        alpha_from: 1.0,
                        alpha_to: 0.0,
                        thickness: 3.0,
                        ease_out: true,
                        follow: None,
                    });
                    j.push_ring(Ring {
                        cell: at,
                        from: 6.0,
                        to: 48.0,
                        age: 0.0,
                        max: 0.34,
                        color: c,
                        alpha_from: 0.95,
                        alpha_to: 0.0,
                        thickness: 2.5,
                        ease_out: true,
                        follow: None,
                    });
                    if j.turn.kos >= 2 && j.turn.shown & SHOWN_DOUBLE_KO == 0 {
                        j.turn.shown |= SHOWN_DOUBLE_KO;
                        callout(&mut commands, j, &mut out, "Double KO!", at, false);
                    }
                }
                if fx.light {
                    j.flash_secs(
                        at,
                        Vec3::new(1.0, 0.88, 0.96),
                        4.8,
                        96.0,
                        0.32,
                        fx.reduced_flash,
                    );
                }
                j.spike_impact(Vec3::new(0.35, 0.24, 0.14), 1.85, 0.80, fx.reduced_flash);
                let k = (j.tune.kick_knockout * 1.65).min(1.0);
                j.kick(k, Some(at), center_cell);
                let recoil = {
                    let d = center_cell - at;
                    if d.length_squared() > 1.0 {
                        Vec2::new(d.x, -d.y).normalize()
                    } else {
                        Vec2::Y
                    }
                };
                cam_kick.impulse(recoil, 16.0, fx.shake, fx.reduced_flash);
                hold_ms = hold_ms.max(if fx.reduced_flash { 30 } else { ko_ms.max(75) });
                urgent_hold = true;
                time_scale.trigger(0.42, 0.46, slow_mo_enabled);
            }
            SimEvent::SuddenDeath { .. } => {
                let k = (j.tune.kick_sudden_death * 1.4).min(1.0);
                j.kick(k, None, center_cell);
                cam_kick.impulse(Vec2::NEG_Y, 6.0, fx.shake, fx.reduced_flash);
            }
            SimEvent::Stamp {
                kind,
                at,
                to,
                size,
                mat,
            } => {
                let at_v = px(at);
                let to_v = px(to);
                let mid = (at_v + to_v) * 0.5;
                let span = at_v.distance(to_v);
                let sz = f32::from(size).max(4.0);
                let is_ult = j.turn.last_cast_ultimate;
                let mat_tones = j.material_tones(mat.0);
                let mat_accent = data
                    .tables
                    .mat(mat)
                    .map(|m| crate::elements::material_colors(&m.name).tip_color())
                    .unwrap_or_else(|| color_of(GOLD_HOT));
                let rune_cols = [
                    Color::WHITE,
                    color_of(GOLD_HOT),
                    color_of("#46E0D8"),
                    mat_accent,
                ];
                let dust_cols = [mat_tones[0], mat_tones[1], color_of(ASH), color_of(BONE)];

                match kind {
                    StampKind::Shatter => {
                        // LOUDEST SEISMIC SPECTACLE: tectonic fractures, landslides & collapses.
                        let huge = sz >= 44.0 || span >= 100.0 || is_ult;
                        if fx.juice {
                            if span >= 12.0 {
                                // Fault Cleaver jagged fissure along `at -> to`.
                                let steps = ((span / 12.0).ceil() as usize).clamp(6, 16);
                                for k in 0..steps {
                                    let f = k as f32 / (steps - 1).max(1) as f32;
                                    let pt = at_v.lerp(to_v, f);
                                    j.burst_sized(
                                        pt,
                                        6,
                                        (34.0, 125.0),
                                        0.75,
                                        (0.65, 1.55),
                                        &dust_cols,
                                        false,
                                        240.0,
                                        (3.0, 1.6),
                                        0.8,
                                        0.0,
                                    );
                                    j.burst_sized(
                                        pt,
                                        4,
                                        (40.0, 115.0),
                                        0.5,
                                        (0.24, 0.58),
                                        &[Color::WHITE, color_of(GOLD_HOT), color_of(CRIMSON_HOT)],
                                        true,
                                        65.0,
                                        (2.5, 1.0),
                                        1.7,
                                        0.0,
                                    );
                                    if k % 3 == 0 {
                                        j.push_ring(Ring {
                                            cell: pt,
                                            from: 3.0,
                                            to: sz * 2.1 + 14.0,
                                            age: 0.0,
                                            max: 0.28,
                                            color: color_of(GOLD_HOT),
                                            alpha_from: 0.92,
                                            alpha_to: 0.0,
                                            thickness: 3.0,
                                            ease_out: true,
                                            follow: None,
                                        });
                                    }
                                }
                            } else {
                                // Expanding shatter shockwave (`crumble_wave` / `tectonic_quake`).
                                let rock_n = ((34 + usize::from(size)) / 2).clamp(26, 72);
                                j.burst_sized(
                                    at_v,
                                    rock_n,
                                    (42.0, sz * 3.4 + 95.0),
                                    0.95,
                                    (0.85, 2.0),
                                    &dust_cols,
                                    false,
                                    250.0,
                                    (3.6, 1.8),
                                    0.7,
                                    0.0,
                                );
                                let spark_n = if huge { 48 } else { 28 };
                                j.burst_sized(
                                    at_v,
                                    spark_n,
                                    (55.0, sz * 3.8 + 115.0),
                                    0.45,
                                    (0.32, 0.78),
                                    &[
                                        Color::WHITE,
                                        color_of(GOLD_HOT),
                                        color_of("#FF8C24"),
                                        color_of(CRIMSON_HOT),
                                    ],
                                    true,
                                    80.0,
                                    (2.8, 1.0),
                                    1.6,
                                    0.0,
                                );
                                j.burst_sized(
                                    at_v,
                                    if huge { 28 } else { 18 },
                                    (16.0, 52.0),
                                    1.1,
                                    (1.1, 2.3),
                                    &[color_of(CHARCOAL), color_of(ASH), color_of(BONE)],
                                    false,
                                    -28.0,
                                    (4.0, 8.2),
                                    1.8,
                                    12.0,
                                );
                                let flash_rot = j.rand() * std::f32::consts::TAU;
                                j.push_core_flash(CoreFlash {
                                    cell: at_v,
                                    size_from: (sz * 1.4 + 14.0).clamp(22.0, 62.0),
                                    size_to: (sz * 2.6 + 26.0).clamp(40.0, 108.0),
                                    age: 0.0,
                                    max: if huge { 0.28 } else { 0.20 },
                                    color_hot: Color::WHITE,
                                    color_cool: color_of(GOLD_HOT),
                                    rot: flash_rot,
                                });
                                j.push_ring(Ring {
                                    cell: at_v,
                                    from: 4.0,
                                    to: sz * 1.45 + 14.0,
                                    age: 0.0,
                                    max: 0.22,
                                    color: Color::WHITE,
                                    alpha_from: 1.0,
                                    alpha_to: 0.0,
                                    thickness: if huge { 4.5 } else { 3.2 },
                                    ease_out: true,
                                    follow: None,
                                });
                                j.push_ring(Ring {
                                    cell: at_v,
                                    from: 8.0,
                                    to: sz * 2.15 + 22.0,
                                    age: 0.0,
                                    max: 0.34,
                                    color: color_of(GOLD_HOT),
                                    alpha_from: 0.96,
                                    alpha_to: 0.0,
                                    thickness: if huge { 3.8 } else { 2.8 },
                                    ease_out: true,
                                    follow: None,
                                });
                                j.push_ring(Ring {
                                    cell: at_v,
                                    from: 12.0,
                                    to: sz * 2.8 + 30.0,
                                    age: 0.0,
                                    max: 0.46,
                                    color: color_of(CRIMSON_HOT),
                                    alpha_from: 0.78,
                                    alpha_to: 0.0,
                                    thickness: 3.0,
                                    ease_out: true,
                                    follow: None,
                                });
                                let rot_steps =
                                    (j.rand() * 4.0).floor() * std::f32::consts::FRAC_PI_2;
                                j.push_scorch(ScorchDecal {
                                    cell: at_v,
                                    size: (sz * 2.2 + 12.0).clamp(26.0, 82.0),
                                    age: 0.0,
                                    max: 45.0,
                                    rot: rot_steps,
                                });
                            }
                            if sz >= 48.0 && j.turn.shown & SHOWN_TERRAIN == 0 {
                                j.turn.shown |= SHOWN_TERRAIN;
                                callout(
                                    &mut commands,
                                    j,
                                    &mut out,
                                    "Tectonic Shatter!",
                                    mid,
                                    false,
                                );
                            }
                        }
                        if fx.light {
                            j.flash_secs(
                                mid,
                                Vec3::new(1.0, 0.70, 0.24),
                                if huge { 5.2 } else { 3.4 },
                                (sz * 2.2 + 32.0).clamp(52.0, 132.0),
                                if huge { 0.34 } else { 0.22 },
                                fx.reduced_flash,
                            );
                        }
                        j.spike_impact(
                            Vec3::new(0.28, 0.18, 0.06) * if huge { 1.35 } else { 0.85 },
                            if huge { 1.55 } else { 0.90 },
                            if huge { 0.65 } else { 0.38 },
                            fx.reduced_flash,
                        );
                        j.kick(if huge { 0.96 } else { 0.68 }, Some(mid), center_cell);
                        cam_kick.impulse(
                            Vec2::NEG_Y,
                            if huge { 17.0 } else { 10.5 },
                            fx.shake,
                            fx.reduced_flash,
                        );
                        let hs = if huge { 64 } else { 42 };
                        hold_ms = hold_ms.max(if fx.reduced_flash { hs.min(28) } else { hs });
                        urgent_hold = true;
                        if huge {
                            time_scale.trigger(0.46, 0.38, slow_mo_enabled);
                        }
                    }
                    StampKind::Erase => {
                        if fx.juice {
                            j.sweeps.push(at, to, size);
                        }
                        // Excavate beams, drills & burrow tunnels.
                        if span >= 16.0 {
                            let beam_ult = sz >= 20.0 || span >= 240.0 || is_ult;
                            let dir = (to_v - at_v).normalize_or(Vec2::X);
                            if fx.juice {
                                let steps = ((span / 16.0).ceil() as usize).clamp(5, 18);
                                for k in 0..steps {
                                    let f = k as f32 / (steps - 1).max(1) as f32;
                                    let pt = at_v.lerp(to_v, f);
                                    j.burst_sized(
                                        pt,
                                        if beam_ult { 6 } else { 3 },
                                        (36.0, 125.0),
                                        0.55,
                                        (0.32, 0.85),
                                        &[
                                            Color::WHITE,
                                            color_of(GOLD_HOT),
                                            color_of("#FF8C24"),
                                            color_of(CRIMSON_HOT),
                                        ],
                                        true,
                                        90.0,
                                        (if beam_ult { 3.2 } else { 2.2 }, 0.9),
                                        1.6,
                                        0.0,
                                    );
                                    j.burst_sized(
                                        pt,
                                        if beam_ult { 4 } else { 2 },
                                        (24.0, 82.0),
                                        0.85,
                                        (0.65, 1.45),
                                        &dust_cols,
                                        false,
                                        230.0,
                                        (2.8, 1.5),
                                        0.8,
                                        0.0,
                                    );
                                    if beam_ult && k % 4 == 0 {
                                        let flash_rot = j.rand() * std::f32::consts::TAU;
                                        j.push_core_flash(CoreFlash {
                                            cell: pt,
                                            size_from: sz * 0.9 + 8.0,
                                            size_to: sz * 1.9 + 18.0,
                                            age: 0.0,
                                            max: 0.18,
                                            color_hot: Color::WHITE,
                                            color_cool: color_of("#FF8C24"),
                                            rot: flash_rot,
                                        });
                                    }
                                }
                                for end_pt in [at_v, to_v] {
                                    j.push_ring(Ring {
                                        cell: end_pt,
                                        from: 3.0,
                                        to: sz * 1.9 + 16.0,
                                        age: 0.0,
                                        max: if beam_ult { 0.30 } else { 0.20 },
                                        color: if beam_ult {
                                            color_of(GOLD_HOT)
                                        } else {
                                            color_of("#FF8C24")
                                        },
                                        alpha_from: 0.98,
                                        alpha_to: 0.0,
                                        thickness: if beam_ult { 3.8 } else { 2.6 },
                                        ease_out: true,
                                        follow: None,
                                    });
                                }
                                if beam_ult && sz >= 24.0 && j.turn.shown & SHOWN_TERRAIN == 0 {
                                    j.turn.shown |= SHOWN_TERRAIN;
                                    callout(&mut commands, j, &mut out, "Obliterated!", mid, false);
                                }
                            }
                            if fx.light {
                                j.flash_secs(
                                    mid,
                                    Vec3::new(1.0, 0.58, 0.18),
                                    if beam_ult { 5.0 } else { 3.0 },
                                    if beam_ult { 112.0 } else { 64.0 },
                                    if beam_ult { 0.28 } else { 0.16 },
                                    fx.reduced_flash,
                                );
                            }
                            j.spike_impact(
                                Vec3::new(0.24, 0.13, 0.04) * if beam_ult { 1.35 } else { 0.65 },
                                if beam_ult { 1.55 } else { 0.65 },
                                if beam_ult { 0.62 } else { 0.26 },
                                fx.reduced_flash,
                            );
                            j.kick(if beam_ult { 0.90 } else { 0.48 }, Some(mid), center_cell);
                            cam_kick.impulse(
                                Vec2::new(-dir.x, dir.y),
                                if beam_ult { 16.5 } else { 7.5 },
                                fx.shake,
                                fx.reduced_flash,
                            );
                            if beam_ult {
                                hold_ms = hold_ms.max(if fx.reduced_flash { 28 } else { 60 });
                                urgent_hold = true;
                                time_scale.trigger(0.48, 0.34, slow_mo_enabled);
                            }
                        } else if fx.juice {
                            // Burrow mole tunneling step: rock chips + bright tracking spark.
                            j.burst_sized(
                                at_v,
                                5,
                                (18.0, 56.0),
                                0.6,
                                (0.30, 0.70),
                                &dust_cols,
                                false,
                                200.0,
                                (2.2, 1.1),
                                1.0,
                                0.0,
                            );
                            j.burst_sized(
                                at_v,
                                3,
                                (22.0, 62.0),
                                0.3,
                                (0.14, 0.30),
                                &[Color::WHITE, color_of(GOLD_HOT)],
                                true,
                                40.0,
                                (2.0, 0.8),
                                1.8,
                                0.0,
                            );
                        }
                    }
                    StampKind::Fill => {
                        // Creation spectacles: pillars, monoliths, domes, boulders, bridges, paint strokes!
                        let huge = sz >= 22.0 || span >= 110.0 || is_ult;
                        if fx.juice {
                            if span >= 12.0 {
                                // Pillar / Monolith / Bridge / Painted Stroke.
                                let steps = ((span / 14.0).ceil() as usize).clamp(4, 16);
                                for k in 0..steps {
                                    let f = k as f32 / (steps - 1).max(1) as f32;
                                    let pt = at_v.lerp(to_v, f);
                                    j.burst_sized(
                                        pt,
                                        if huge { 5 } else { 3 },
                                        (22.0, 86.0),
                                        0.7,
                                        (0.28, 0.72),
                                        &rune_cols,
                                        true,
                                        45.0,
                                        (if huge { 2.8 } else { 2.2 }, 0.9),
                                        1.5,
                                        6.0,
                                    );
                                    j.burst_sized(
                                        pt,
                                        if huge { 4 } else { 2 },
                                        (16.0, 58.0),
                                        0.95,
                                        (0.55, 1.30),
                                        &dust_cols,
                                        false,
                                        180.0,
                                        (2.6, 1.4),
                                        0.9,
                                        0.0,
                                    );
                                }
                                for end_pt in [at_v, to_v] {
                                    j.push_ring(Ring {
                                        cell: end_pt,
                                        from: 3.0,
                                        to: sz * 1.45 + 14.0,
                                        age: 0.0,
                                        max: if huge { 0.30 } else { 0.20 },
                                        color: mat_accent,
                                        alpha_from: 0.95,
                                        alpha_to: 0.0,
                                        thickness: if huge { 3.4 } else { 2.2 },
                                        ease_out: true,
                                        follow: None,
                                    });
                                }
                                if huge {
                                    j.push_ring(Ring {
                                        cell: at_v,
                                        from: 6.0,
                                        to: sz * 2.2 + 24.0,
                                        age: 0.0,
                                        max: 0.38,
                                        color: color_of(GOLD_HOT),
                                        alpha_from: 0.85,
                                        alpha_to: 0.0,
                                        thickness: 3.0,
                                        ease_out: true,
                                        follow: None,
                                    });
                                }
                            } else {
                                // Boulder drop / Bastion dome / Landslide disc.
                                let chunks = ((18 + usize::from(size)) / 2).clamp(16, 48);
                                j.burst_sized(
                                    at_v,
                                    chunks,
                                    (34.0, sz * 3.0 + 75.0),
                                    0.95,
                                    (0.65, 1.65),
                                    &dust_cols,
                                    false,
                                    240.0,
                                    (3.2, 1.6),
                                    0.8,
                                    0.0,
                                );
                                j.burst_sized(
                                    at_v,
                                    if huge { 34 } else { 20 },
                                    (42.0, sz * 3.2 + 88.0),
                                    0.45,
                                    (0.28, 0.74),
                                    &rune_cols,
                                    true,
                                    55.0,
                                    (2.6, 0.9),
                                    1.6,
                                    5.0,
                                );
                                let flash_rot = j.rand() * std::f32::consts::TAU;
                                j.push_core_flash(CoreFlash {
                                    cell: at_v,
                                    size_from: (sz * 1.1 + 10.0).clamp(18.0, 48.0),
                                    size_to: (sz * 2.2 + 22.0).clamp(32.0, 86.0),
                                    age: 0.0,
                                    max: if huge { 0.22 } else { 0.16 },
                                    color_hot: Color::WHITE,
                                    color_cool: mat_accent,
                                    rot: flash_rot,
                                });
                                j.push_ring(Ring {
                                    cell: at_v,
                                    from: 4.0,
                                    to: sz * 1.35 + 12.0,
                                    age: 0.0,
                                    max: 0.22,
                                    color: Color::WHITE,
                                    alpha_from: 0.96,
                                    alpha_to: 0.0,
                                    thickness: if huge { 3.8 } else { 2.6 },
                                    ease_out: true,
                                    follow: None,
                                });
                                j.push_ring(Ring {
                                    cell: at_v,
                                    from: 6.0,
                                    to: sz * 2.1 + 18.0,
                                    age: 0.0,
                                    max: 0.34,
                                    color: mat_accent,
                                    alpha_from: 0.92,
                                    alpha_to: 0.0,
                                    thickness: if huge { 3.2 } else { 2.4 },
                                    ease_out: true,
                                    follow: None,
                                });
                            }
                        }
                        if fx.light {
                            j.flash_secs(
                                mid,
                                linear(mat_accent) * 0.75 + Vec3::splat(0.25),
                                if huge { 3.8 } else { 2.2 },
                                (sz * 2.0 + 28.0).clamp(40.0, 104.0),
                                if huge { 0.26 } else { 0.16 },
                                fx.reduced_flash,
                            );
                        }
                        if huge {
                            j.spike_impact(
                                Vec3::new(0.18, 0.14, 0.06),
                                0.95,
                                0.40,
                                fx.reduced_flash,
                            );
                            j.kick(0.72, Some(mid), center_cell);
                            let kick_dir = if (to_v.y - at_v.y).abs() > 20.0 {
                                Vec2::Y
                            } else {
                                Vec2::NEG_Y
                            };
                            cam_kick.impulse(kick_dir, 11.5, fx.shake, fx.reduced_flash);
                            hold_ms = hold_ms.max(if fx.reduced_flash { 24 } else { 42 });
                        } else {
                            j.kick(0.26, Some(mid), center_cell);
                            cam_kick.impulse(Vec2::NEG_Y, 3.8, fx.shake, fx.reduced_flash);
                        }
                    }
                    StampKind::Transmute => {
                        // Petrify Wave / Transmute Orb alchemical crystalline surge.
                        if fx.juice {
                            j.burst_sized(
                                at_v,
                                28,
                                (28.0, sz * 2.8 + 60.0),
                                0.4,
                                (0.35, 0.85),
                                &rune_cols,
                                true,
                                -12.0,
                                (2.6, 0.9),
                                1.5,
                                14.0,
                            );
                            j.push_ring(Ring {
                                cell: at_v,
                                from: 3.0,
                                to: sz * 1.25 + 10.0,
                                age: 0.0,
                                max: 0.24,
                                color: Color::WHITE,
                                alpha_from: 0.96,
                                alpha_to: 0.0,
                                thickness: 3.2,
                                ease_out: true,
                                follow: None,
                            });
                            j.push_ring(Ring {
                                cell: at_v,
                                from: 5.0,
                                to: sz * 1.9 + 16.0,
                                age: 0.0,
                                max: 0.36,
                                color: mat_accent,
                                alpha_from: 0.90,
                                alpha_to: 0.0,
                                thickness: 2.6,
                                ease_out: true,
                                follow: None,
                            });
                        }
                        if fx.light {
                            j.flash_secs(
                                at_v,
                                linear(mat_accent) * 0.65 + Vec3::new(0.2, 0.35, 0.35),
                                3.4,
                                (sz * 2.2 + 28.0).clamp(44.0, 96.0),
                                0.24,
                                fx.reduced_flash,
                            );
                        }
                        j.spike_impact(Vec3::new(0.10, 0.16, 0.18), 0.72, 0.30, fx.reduced_flash);
                        j.kick(0.46, Some(at_v), center_cell);
                        cam_kick.impulse(Vec2::Y, 5.5, fx.shake, fx.reduced_flash);
                    }
                }
            }
            SimEvent::SupportLost { at, mat, .. } if fx.juice => {
                let tones = j.material_tones(mat.0);
                j.burst(
                    px(at),
                    16,
                    (16.0, 42.0),
                    0.85,
                    (0.3, 0.65),
                    &tones,
                    false,
                    105.0,
                );
            }
            SimEvent::Footstep { mat, at, .. } if fx.juice => {
                let tones = j.material_tones(mat.0);
                j.burst(
                    px(at),
                    2,
                    (4.0, 10.0),
                    0.8,
                    (0.2, 0.4),
                    &tones[..2],
                    false,
                    60.0,
                );
            }
            SimEvent::Landed { mat, at, speed, .. } if fx.juice && speed > 384 => {
                let tones = j.material_tones(mat.0);
                j.burst_sized(
                    px(at),
                    10,
                    (10.0, 28.0),
                    0.65,
                    (0.35, 0.7),
                    &tones,
                    false,
                    130.0,
                    (1.8, 1.0),
                    1.4,
                    0.0,
                );
            }
            _ => {}
        }
    }
    // Multi-kill-sized hit: 30+ damage across two or more artificers in one frame.
    if frame_damage >= 30 && frame_hit.count_ones() >= 2 {
        hold_ms = hold_ms.max(if fx.reduced_flash { 35 } else { ko_ms.max(68) });
        urgent_hold = true;
        time_scale.trigger(0.48, 0.38, slow_mo_enabled);
    }
    if fx.hitstop && hold_ms > 0 {
        clock.hold = clock.hold.max(f32::from(hold_ms) / 1000.0);
        if !urgent_hold {
            j.hitstop_cooldown = if j.chain_blasts >= 3 {
                CHAIN_HITSTOP_COOLDOWN_S
            } else {
                0.14
            };
        }
    }

    // FLOOR GONE!: a watched artificer is no longer standing.
    let mut i = 0;
    while i < j.floor_watch.len() {
        let (id, left) = j.floor_watch[i];
        let falling = wiz(id).is_some_and(|w| w.alive && !w.grounded);
        if falling && fx.juice && j.turn.shown & SHOWN_FLOOR == 0 {
            j.turn.shown |= SHOWN_FLOOR;
            let at = wiz(id).map_or(Vec2::ZERO, |w| px(w.pos));
            callout(&mut commands, j, &mut out, "Floor Gone!", at, false);
            j.floor_watch.swap_remove(i);
        } else if left <= 0.0 || falling {
            j.floor_watch.swap_remove(i);
        } else {
            j.floor_watch[i].1 = left - 1.0 / 60.0;
            i += 1;
        }
    }
    j.last.clear();
    j.last.extend(
        actors
            .artificers
            .iter()
            .filter(|w| w.alive)
            .map(|w| (w.id, w.grounded, w.pos)),
    );
}

fn ramp_color(ramp: &[Color], t: f32) -> Color {
    match ramp.len() {
        0 => Color::WHITE,
        1 => ramp[0],
        n => {
            let x = t.clamp(0.0, 1.0) * (n - 1) as f32;
            let i = (x.floor() as usize).min(n - 2);
            ramp[i].mix(&ramp[i + 1], x - i as f32)
        }
    }
}

/// Emitters: brighter, thicker elemental projectile trails, hover motes, stain drips.
fn emit(j: &mut Juice, actors: &Actors, tables: &sim::Tables, retreat: bool) {
    let prev = std::mem::take(&mut j.trail);
    for b in &actors.bodies {
        let p = px(b.pos);
        let (el, shape) = actors.body_style(b, tables);
        let tip = el.tip_color();
        let core = Color::srgb_u8(el.core[0], el.core[1], el.core[2]);
        let from = prev
            .iter()
            .find(|(id, _)| *id == b.id)
            .map_or(p, |(_, q)| *q);
        let delta = p - from;
        let steps = ((delta.length() * 0.85).ceil() as usize).clamp(2, 12);
        let ribbon_sz = match shape {
            ProjectileShape::Bomb | ProjectileShape::Canister | ProjectileShape::Saw => 3.4,
            _ => 2.8,
        };
        for k in 0..steps {
            let q = from + delta * (k as f32 / steps as f32);
            let l = 0.18 + 0.10 * j.rand();
            let col = if k % 2 == 0 { core } else { tip };
            let vel = Vec2::new(j.spread(), j.spread()) * 6.0;
            j.push(Particle {
                pos: q,
                vel,
                life: l,
                max: l,
                color: col,
                ramp: false,
                glow: true,
                gravity: 0.0,
                resting: false,
                size_from: ribbon_sz,
                size_to: 0.9,
                drag: 2.2,
                sway: 0.0,
            });
        }
        // Shed energetic trailing sparks / elemental wisps behind every projectile in flight.
        let spark_col = match shape {
            ProjectileShape::Bomb | ProjectileShape::Canister => color_of(GOLD_HOT),
            _ => tip,
        };
        for _ in 0..2 {
            let l = 0.25 + 0.22 * j.rand();
            let jit = Vec2::new(j.spread(), j.spread()) * 2.0;
            let vel = Vec2::new(j.spread() * 26.0, j.spread() * 26.0 - 12.0);
            j.push(Particle {
                pos: p + jit,
                vel,
                life: l,
                max: l,
                color: spark_col,
                ramp: matches!(shape, ProjectileShape::Bomb | ProjectileShape::Canister),
                glow: true,
                gravity: if matches!(shape, ProjectileShape::Flask) {
                    110.0
                } else {
                    25.0
                },
                resting: false,
                size_from: 2.2,
                size_to: 0.8,
                drag: 1.6,
                sway: 5.0,
            });
        }
        // Bombs and canisters also trail chunky rising smoke puffs.
        if matches!(shape, ProjectileShape::Bomb | ProjectileShape::Canister) {
            let sl = 0.45 + 0.35 * j.rand();
            let jit = Vec2::new(j.spread(), j.spread()) * 1.5;
            let vx = j.spread() * 8.0;
            j.push(Particle {
                pos: p + jit,
                vel: Vec2::new(vx, -16.0),
                life: sl,
                max: sl,
                color: color_of(ASH),
                ramp: false,
                glow: false,
                gravity: -20.0,
                resting: false,
                size_from: 2.4,
                size_to: 4.4,
                drag: 1.8,
                sway: 6.0,
            });
        }
        // Burrowing projectiles emit a high-contrast tracking spark + rock chips so they stay
        // unmistakably legible while tunneling underground (`terrain-flux-spec.md` §4.3).
        if b.burrowing {
            j.burst_sized(
                p,
                3,
                (16.0, 52.0),
                0.5,
                (0.18, 0.36),
                &[Color::WHITE, color_of(GOLD_HOT), color_of("#46E0D8")],
                true,
                30.0,
                (2.6, 1.0),
                1.8,
                0.0,
            );
            j.burst_sized(
                p,
                2,
                (12.0, 38.0),
                0.7,
                (0.30, 0.65),
                &[color_of(ASH), color_of(BONE)],
                false,
                190.0,
                (2.0, 1.0),
                1.0,
                0.0,
            );
        }
        j.trail.push((b.id, p));
    }
    for wz in actors.artificers.iter().filter(|w| w.alive) {
        let feet = px(wz.pos) + Vec2::new(0.0, 7.0);
        if wz.hovering && j.frame.is_multiple_of(5) {
            let c = color_of(if retreat { AMBER } else { MOTE });
            let x = j.spread() * 3.0;
            j.burst(
                feet + Vec2::new(x, 0.0),
                1,
                (6.0, 14.0),
                -0.8,
                (0.3, 0.6),
                &[c],
                true,
                30.0,
            );
        }
        // A drip every 12–18 frames per stained artificer.
        let id = u32::from(wz.id.0);
        let period = 12 + (id * 7) % 7;
        if !(j.frame + id * 5).is_multiple_of(period) {
            continue;
        }
        if let Some(k) = wz.stains.iter().position(|&g| g > 0)
            && k < STAINS.len()
        {
            let c = color_of(STAINS[k]);
            let x = j.spread() * 3.0;
            let at = px(wz.pos) + Vec2::new(x, 2.0);
            let (up, glow, g) = if k == STAIN_BURNING {
                (1.0, true, -40.0)
            } else {
                (-0.5, false, 120.0)
            };
            j.burst(at, 1, (2.0, 6.0), up, (0.4, 0.8), &[c], glow, g);
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct SimFx<'w, 's> {
    time_scale: ResMut<'w, PresentationTimeScale>,
    post_impact: ResMut<'w, PostImpact>,
    juice: ResMut<'w, Juice>,
    lights: ResMut<'w, Lights>,
    batches: ResMut<'w, FxBatches>,
    meshes: ResMut<'w, Assets<Mesh>>,
    load: ResMut<'w, FxLoad>,
    hover: Res<'w, hover::HoverGauges>,
    discharge: Option<Res<'w, crate::spell_fx::discharge::Discharges>>,
    ring_px: Local<'s, Vec<(Vec2, Color, f32)>>,
    cover: Local<'s, crate::spell_fx::cover::Cover>,
}

/// One mesh per effect layer (`quad_batch.rs`): particles + shockwave rings, core flashes,
/// scorch decals and the aim arc. Replaces ~2,800 pooled sprites whose per-frame colour/size
/// changes each minted a new GPU material (P1-2).
#[derive(Resource)]
struct FxBatches {
    parts: QuadBatch,
    /// Flying Balls and other emitters, with their marks.
    tips: QuadBatch,
    /// Element color on infused Liquid streams.
    dye: QuadBatch,
    core: QuadBatch,
    scorch: QuadBatch,
    arc: QuadBatch,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn simulate(
    mut commands: Commands,
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    data: Res<GameData>,
    clock: Res<SimClock>,
    actors: Res<Actors>,
    input: Res<LocalInput>,
    pointer: Res<Pointer>,
    paint: Option<Res<crate::paint::PaintState>>,
    source: Res<WorldSource>,
    rig: Res<CameraRig>,
    mut sim_fx: SimFx,
    mut sprites: Query<(&mut Sprite, &mut Transform, &mut Visibility), Without<Text2d>>,
    mut roots: Query<(&mut Transform, &mut Visibility), (Without<Sprite>, Without<Text2d>)>,
    mut texts: TextQuery,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let fx = cfg.fx;
    let j = &mut *sim_fx.juice;
    let want_cb = fx.colorblind.min(3);
    if j.colorblind_mode != want_cb {
        j.seat_colors =
            crate::palette::colorblind_player_colors(&data.present.render.player_colors, want_cb);
        j.colorblind_mode = want_cb;
    }
    let time_scale = &mut *sim_fx.time_scale;
    let post_impact = &mut *sim_fx.post_impact;
    let lights = &mut *sim_fx.lights;
    let batches = &mut *sim_fx.batches;
    let meshes = &mut *sim_fx.meshes;
    let frozen = clock.hold > 0.0;
    let raw_dt = time.delta_secs().min(0.05);
    // Advance presentation slow-mo window on real time so it always returns smoothly to 1.0×.
    time_scale.step(raw_dt, fx.hitstop && !fx.reduced_flash);
    let dt = if frozen {
        0.0
    } else {
        raw_dt * time_scale.scale
    };
    if !frozen {
        j.frame = j.frame.wrapping_add(1);
    }
    // Exponentially decay full-screen impact flash & dynamic bloom/exposure spike (tau ~105 ms).
    let decay = (-raw_dt / 0.105).exp();
    j.impact_flash_rgb *= decay;
    j.impact_bloom *= decay;
    j.impact_exposure *= decay;
    if j.impact_bloom < 0.005 {
        j.impact_bloom = 0.0;
    }
    if j.impact_exposure < 0.005 {
        j.impact_exposure = 0.0;
    }
    if j.impact_flash_rgb.length_squared() < 1e-6 {
        j.impact_flash_rgb = Vec3::ZERO;
    }
    *post_impact = if fx.light || fx.juice {
        clamp_post_impact(
            j.impact_flash_rgb,
            j.impact_bloom,
            j.impact_exposure,
            fx.reduced_flash,
        )
    } else {
        PostImpact::default()
    };

    let (w, h) = source.size();
    let cells = source.cells();
    let blocked = |p: Vec2, blocks: &[bool; 256]| {
        let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
        x >= 0
            && y >= 0
            && x < i32::from(w)
            && y < i32::from(h)
            && blocks[usize::from(cells[y as usize * usize::from(w) + x as usize].mat.0)]
    };
    let retreat = actors.turn.is_some_and(|t| t.phase == TurnPhase::Retreat);
    if fx.juice && !frozen {
        emit(j, &actors, &data.tables, retreat);
    }

    // Particles.
    let blocks = &j.blocks;
    let ramp = &j.ramp;
    let elapsed = time.elapsed_secs();
    j.parts.retain_mut(|p| {
        p.life -= dt;
        if p.life <= 0.0 {
            return false;
        }
        if p.ramp {
            p.color = ramp_color(ramp, 1.0 - p.life / p.max);
        }
        if !p.resting {
            p.vel.y += p.gravity * dt;
            if p.sway > 0.0 {
                p.vel.x += ((elapsed * 6.5 + p.pos.y * 0.15).sin() * p.sway) * dt;
            }
            p.vel *= 1.0 - (p.drag * dt).min(0.6);
            let next = p.pos + p.vel * dt;
            if p.gravity > 0.0 && !p.glow && blocked(next, blocks) {
                if p.vel.y > 0.0 && !blocked(Vec2::new(next.x, p.pos.y), blocks) {
                    p.resting = true;
                    p.pos.x = next.x;
                } else {
                    p.vel = Vec2::ZERO;
                }
            } else {
                p.pos = next;
            }
        } else if !blocked(p.pos + Vec2::Y, blocks) {
            p.resting = false;
        }
        true
    });
    if j.next > j.parts.len() {
        j.next = 0;
    }
    // Chunky multi-layered shockwave & identity pulse rings (bounded at MAX_RING_PIXELS).
    let ring_px = &mut *sim_fx.ring_px;
    ring_px.clear();
    j.rings.retain_mut(|r| {
        r.age += dt;
        let t_lin = (r.age / r.max.max(0.001)).clamp(0.0, 1.0);
        if r.age >= r.max {
            return false;
        }
        if let Some(wid) = r.follow
            && let Some(w) = actors.artificers.iter().find(|w| w.id == wid && w.alive)
        {
            r.cell = px(w.pos);
        }
        let t = if r.ease_out {
            1.0 - (1.0 - t_lin).powi(2)
        } else {
            t_lin
        };
        let rad = r.from + (r.to - r.from).max(0.0) * t;
        let alpha = (r.alpha_from + (r.alpha_to - r.alpha_from) * t_lin).clamp(0.0, 1.0);
        let col = r.color.with_alpha(alpha);
        let budget = MAX_RING_PIXELS.saturating_sub(ring_px.len());
        if budget >= 12 {
            let step_px = (r.thickness * 0.85).max(1.0);
            let n = ((rad * std::f32::consts::TAU / step_px) as usize)
                .clamp(16, 140)
                .min(budget);
            let thick = (r.thickness * (1.0 - 0.35 * t_lin)).max(1.0);
            for k in 0..n {
                let a = k as f32 / n as f32 * std::f32::consts::TAU;
                ring_px.push((r.cell + Vec2::new(a.cos(), a.sin()) * rad, col, thick));
            }
        }
        true
    });
    if j.ring_next > j.rings.len() {
        j.ring_next = 0;
    }
    let quad = |pos: Vec2| cell_to_world(pos.floor() + Vec2::splat(0.5), actors.size);
    batches.parts.clear();
    for p in &j.parts {
        let fade = (p.life / p.max).clamp(0.0, 1.0);
        let age_frac = 1.0 - fade;
        let sz = (p.size_from + (p.size_to - p.size_from) * age_frac).max(0.75);
        let a = if p.glow {
            fade.powf(0.45)
        } else {
            (fade.min(0.35) / 0.35) * 0.88
        };
        batches
            .parts
            .push(quad(p.pos), Vec2::splat(sz), 0.0, p.color.with_alpha(a));
    }
    for &(pos, color, sz) in ring_px.iter() {
        batches.parts.push(quad(pos), Vec2::splat(sz), 0.0, color);
    }
    j.sweeps.step(dt);
    let mut stroke = |a: Vec2, b: Vec2, width: f32, colour: [u8; 4]| {
        let centre = cell_to_world((a + b) * 0.5 + Vec2::splat(0.5), actors.size);
        if a == b {
            batches.parts.push_rgba(centre, Vec2::splat(width), colour);
        } else {
            let delta = b - a;
            let [r, g, blue, alpha] = colour;
            batches.parts.push(
                centre,
                Vec2::new(delta.length() + 0.5, width),
                -delta.to_angle(),
                Color::srgba_u8(r, g, blue, alpha),
            );
        }
    };
    source.for_each_trace(|trace| {
        crate::spell_fx::tracer::draw(trace, &data.tables, fx.reduced_flash, &mut stroke);
    });
    if fx.juice
        && let Some(pulse) = &sim_fx.discharge
    {
        let phone = crate::ui_view::core::try_with(|c| {
            c.shell.model.layout() == ui::LayoutMode::CompactTouch
        })
        .unwrap_or(rig.view.y < 500.);
        pulse.draw(fx.reduced_flash, phone, stroke);
    }
    let place = |x: i32, y: i32, w: i32, h: i32| {
        let size = Vec2::new(w as f32, h as f32);
        let centre = Vec2::new(x as f32, y as f32) + size * 0.5;
        (cell_to_world(centre, actors.size), size)
    };
    let mut rect = |x: i32, y: i32, w: i32, h: i32, colour: [u8; 4]| {
        let (centre, size) = place(x, y, w, h);
        batches.parts.push_rgba(centre, size, colour);
    };
    j.sweeps.draw(fx.reduced_flash, &mut rect);
    source.draw_storm(fx.reduced_flash, &mut rect);
    source.draw_travel(fx.reduced_flash, &mut rect);
    batches.parts.commit(meshes);
    batches.tips.clear();
    // Stamps and plain marks go into one layer, so each Ball covers the marks of those before it.
    let [u, v] = crate::spell_fx::glass::WHITE;
    sim_fx.cover.draw(
        actors.size,
        |tips| source.for_each_emitter(|tip| tips.push(tip)),
        |tip, stamp, rect| {
            crate::spell_fx::draw_tip(
                tip,
                &data.tables,
                actors.size,
                fx.reduced_flash,
                Some(stamp),
                rect,
            );
        },
        |m| {
            let centre = cell_to_world(m.middle(), actors.size);
            let uv = m.uv.unwrap_or([u, v, u, v]);
            batches.tips.push_stamp(centre, m.extent(), uv, m.colour);
        },
    );
    batches.tips.commit(meshes);
    batches.dye.clear();
    j.sweeps.dye.draw(
        actors.size.0,
        &data.tables,
        fx.reduced_flash,
        &mut |x, y, w, h, colour| {
            let (centre, size) = place(x, y, w, h);
            batches.dye.push_rgba(centre, size, colour);
        },
    );
    batches.dye.commit(meshes);
    sim_fx.load.particles = u32::try_from(j.parts.len() + ring_px.len()).unwrap_or(u32::MAX);

    // Core fireball / muzzle flash burst sprites.
    j.core_flashes.retain_mut(|cf| {
        cf.age += dt;
        cf.age < cf.max
    });
    if j.core_next > j.core_flashes.len() {
        j.core_next = 0;
    }
    batches.core.clear();
    for cf in &j.core_flashes {
        let t = (cf.age / cf.max.max(0.001)).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(2);
        let sz = cf.size_from + (cf.size_to - cf.size_from) * ease;
        let alpha = (1.0 - t * t).clamp(0.0, 1.0) * if fx.reduced_flash { 0.30 } else { 0.95 };
        let hot = if fx.reduced_flash {
            cf.color_hot.mix(&cf.color_cool, 0.55)
        } else {
            cf.color_hot
        };
        batches.core.push(
            cell_to_world(cf.cell, actors.size),
            Vec2::splat(sz),
            cf.rot,
            hot.mix(&cf.color_cool, t).with_alpha(alpha),
        );
    }
    batches.core.commit(meshes);

    // Persistent fading scorch/crater impact decals (above terrain, behind artificers).
    j.scorches.retain_mut(|sc| {
        sc.age += dt;
        sc.age < sc.max
    });
    if j.scorch_next > j.scorches.len() {
        j.scorch_next = 0;
    }
    let soot_col = color_of("#101118");
    let ember_col = color_of("#FF6A1A");
    batches.scorch.clear();
    for sc in &j.scorches {
        // Hot glowing ember-rim phase over first 2.0 s, cooling into subtle crater soot char.
        let hot = (1.0 - sc.age / 2.0).clamp(0.0, 1.0);
        let fade = ((sc.max - sc.age) / 10.0).clamp(0.0, 1.0);
        let alpha = (0.28 + 0.38 * hot) * fade;
        batches.scorch.push(
            cell_to_world(sc.cell, actors.size),
            Vec2::splat(sc.size),
            sc.rot,
            soot_col.mix(&ember_col, hot * 0.85).with_alpha(alpha),
        );
    }
    batches.scorch.commit(meshes);

    if fx.light {
        push_lights(j, &actors, &data.tables, &input, dt, lights);
    }

    // Floating text (popping damage numbers with elastic scale-punch + apex hang).
    let ppc = rig.ppc.max(1.0);
    if (ppc - j.font_ppc).abs() > 0.01 {
        j.font_ppc = ppc;
        for f in j.floaters.iter().filter(|f| f.number.is_some()) {
            for e in f.texts {
                if let Ok((_, _, mut font)) = texts.get_mut(e) {
                    font.font_size = FontSize::Px(f32::from(j.tune.number_px) * ppc * 1.28);
                }
            }
        }
    }
    let to_screen = |cell: Vec2| (cell_to_world(cell, actors.size) - rig.center) * rig.ppc;
    let rise_px = f32::from(j.tune.number_rise_px) * ppc * 1.65;
    let line = f32::from(j.tune.callout_px) * 1.2;
    let top = rig.view.y / 2.0 - f32::from(j.tune.callout_px) * 1.8;
    let mut slot = 0.0;
    let plates = j.plates();
    let number_px = f32::from(j.tune.number_px) * ppc * 1.28;
    j.floaters.retain_mut(|f| {
        f.age += dt;
        // 240 ms elastic scale-punch decay (1.0 -> 0.0).
        f.pop = (f.pop - dt * 4.2).max(0.0);
        if let Some(n) = f.number.as_mut() {
            n.2 += dt;
        }
        if f.age >= f.max {
            commands.entity(f.root).despawn();
            return false;
        }
        let Ok((mut tf, mut vis)) = roots.get_mut(f.root) else {
            return true; // spawned this frame
        };
        let p = match f.anchor {
            Some(a) => {
                let k = (f.age / f.max).min(1.0);
                let arc_x = f.vel_x * (1.0 - (1.0 - k).powi(2));
                to_screen(a) + Vec2::new(arc_x, rise_px * damage_rise_curve(k))
            }
            None => {
                let y = top - slot;
                slot += line;
                Vec2::new(0.0, y)
            }
        };
        let scale = if f.number.is_some() {
            damage_pop_scale(f.pop, f.base_scale)
        } else {
            1.0 + 0.28 * f.pop
        };
        let p = match f.number {
            Some((_, total, _)) => {
                let size = leader::number_size(total, f.ko, number_px * scale);
                leader::beside(p, size, rig.view, &plates)
            }
            None => p,
        };
        tf.translation = p.round().extend(Z_TEXT);
        tf.scale = Vec3::splat(scale);
        let fade = ((f.max - f.age) / 0.30).clamp(0.0, 1.0);
        for e in f.texts {
            if let Ok((_, mut c, _)) = texts.get_mut(e) {
                c.0 = c.0.with_alpha(fade);
            }
        }
        *vis = Visibility::Inherited;
        true
    });

    // Retreat countdown at the active artificer's feet (CD §5.2).
    let countdown = actors
        .turn
        .filter(|t| fx.juice && t.phase == TurnPhase::Retreat)
        .and_then(|t| t.ticks_left)
        .zip(actors.active());
    match countdown {
        Some((ticks, wz)) => {
            if j.retreat.is_none() {
                let font = j.body_font.clone();
                let (root, texts) =
                    spawn_text(&mut commands, "", &font, 9.0 * ppc, color_of(AMBER), ppc);
                j.retreat = Some(Floater {
                    root,
                    texts,
                    anchor: None,
                    age: 0.0,
                    max: 0.0,
                    number: None,
                    pop: 0.0,
                    base_scale: 1.0,
                    vel_x: 0.0,
                    self_hit: false,
                    ko: false,
                });
            }
            if let Some(f) = &j.retreat {
                let secs = ticks.div_ceil(60);
                set_text(&mut texts, f, &format!("Retreat {secs}"));
                if let Ok((_, mut c, _)) = texts.get_mut(f.texts[4]) {
                    c.0 = color_of(if secs <= 1 { WARN } else { AMBER });
                }
                if let Ok((mut tf, mut vis)) = roots.get_mut(f.root) {
                    // Pulse as each second starts.
                    let frac = (ticks % 60) as f32 / 60.0;
                    tf.scale = Vec3::splat(1.0 + 0.2 * frac * frac * frac);
                    tf.translation = to_screen(px(wz.pos) + Vec2::new(0.0, 14.0))
                        .round()
                        .extend(Z_TEXT);
                    *vis = Visibility::Inherited;
                }
            }
        }
        None => {
            if let Some(f) = j.retreat.take() {
                commands.entity(f.root).despawn();
            }
        }
    }

    // Persistent world-space `▼ YOU` tag on every living local artificer (U1 §2).
    // Spectators (`local_seat == None`) and the title attract scene show no marker.
    let local_artificers: Vec<&ArtificerView> = if fx.juice {
        match actors.local_seat {
            Some(seat) => actors
                .artificers
                .iter()
                .filter(|w| w.alive && w.seat == Some(seat))
                .collect(),
            None => Vec::new(),
        }
    } else {
        Vec::new()
    };
    j.you_markers.retain(|m| {
        let keep = local_artificers.iter().any(|w| w.id == m.artificer);
        if !keep {
            commands.entity(m.root).despawn();
        }
        keep
    });
    let you_font_px = (6.0 * ppc).max(11.0);
    let you_outline = (0.5 * ppc).max(1.0);
    for w in &local_artificers {
        if !j.you_markers.iter().any(|m| m.artificer == w.id) {
            let seat = w.seat.map_or(0, |s| usize::from(s.0));
            let c = j
                .seat_colors
                .get(seat % j.seat_colors.len().max(1))
                .copied()
                .unwrap_or(Color::WHITE);
            let font = j.body_font.clone();
            let chev = j.you_chevron.clone();
            j.you_markers.push(spawn_you_marker(
                &mut commands,
                w.id,
                &font,
                &chev,
                you_font_px,
                c,
                you_outline,
            ));
        }
    }
    let round = actors.turn.map_or(1, |t| t.round);
    let is_local_turn = actors.local_seat.is_some()
        && actors.turn.is_some_and(|t| {
            t.active_seat == actors.local_seat
                && matches!(t.phase, TurnPhase::TurnIntro | TurnPhase::Action)
        });
    let emphasized = round <= 1 || is_local_turn;
    let alpha = if emphasized { 1.0 } else { 0.55 };
    let bounce = if emphasized {
        (time.elapsed_secs() * YOU_BOUNCE_HZ * std::f32::consts::TAU).sin() * YOU_BOUNCE_PX
    } else {
        0.0
    };
    let chev_scale = ppc.round().max(1.0);
    for m in &j.you_markers {
        let Some(w) = local_artificers.iter().find(|w| w.id == m.artificer) else {
            continue;
        };
        let seat = w.seat.map_or(0, |s| usize::from(s.0));
        let face_col = j
            .seat_colors
            .get(seat % j.seat_colors.len().max(1))
            .copied()
            .unwrap_or(Color::WHITE)
            .with_alpha(alpha);
        let ink_col = color_of(INK).with_alpha(alpha);
        // The hover gauge takes the arrow's place while it shows, and the name stands on it.
        let gauge = sim_fx.hover.over_head(w.id);
        let bounce = bounce * (1.0 - gauge);
        // TeamPip top sits at `w.pos.y - 20.5`; anchor chevron 6 cell-px above pip.
        let lift = crate::sprites::you_lift(w, &actors.artificers);
        let anchor_cell = px(w.pos) + Vec2::new(0.0, -26.5 - lift - bounce);
        if let Ok((mut tf, mut vis)) = roots.get_mut(m.root) {
            tf.translation = to_screen(anchor_cell).round().extend(Z_TEXT);
            *vis = Visibility::Inherited;
        }
        if let Ok((mut ttf, _)) = roots.get_mut(m.text_group) {
            ttf.translation = Vec3::new(
                0.0,
                if emphasized {
                    (6.5 * ppc).round()
                } else {
                    ((1.5 + 5.0 * gauge) * ppc).round()
                },
                0.0,
            );
        }
        for (idx, &e) in m.texts.iter().enumerate() {
            if let Ok((_, mut col, mut font)) = texts.get_mut(e) {
                col.0 = if idx == 4 { face_col } else { ink_col };
                // Any `TextFont` write re-shapes and re-lays out the text: only on a real change.
                if !matches!(font.font_size, FontSize::Px(px) if px == you_font_px) {
                    font.font_size = FontSize::Px(you_font_px);
                }
            }
        }
        if let Ok((mut spr, mut ctf, mut cvis)) = sprites.get_mut(m.chevron) {
            let arrow = face_col.with_alpha(alpha * (1.0 - gauge));
            if spr.color != arrow {
                spr.color = arrow;
            }
            ctf.scale = Vec3::splat(chev_scale);
            *cvis = if emphasized {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    }

    // Touch keeps the cancellation target at the finger anchor. Both
    // layouts show elevation and charge above the active Artificer.
    // Freehand painting uses its own reach ring and ink gauge.
    let in_paint_mode = paint.as_ref().is_some_and(|p| p.paint_mode);
    if fx.juice
        && !in_paint_mode
        && let Some(sling) = pointer.slingshot
    {
        let ring_e = *j.slingshot_ring.get_or_insert_with(|| {
            commands
                .spawn((
                    Sprite {
                        image: j.slingshot_ring_img.clone(),
                        ..default()
                    },
                    Transform::from_xyz(0.0, 0.0, Z_TEXT - 0.5),
                    Visibility::Hidden,
                    RenderLayers::layer(SCREEN_LAYER),
                ))
                .id()
        });
        let anchor_scr = Vec2::new(
            sling.anchor.x - rig.view.x * 0.5,
            rig.view.y * 0.5 - sling.anchor.y,
        );
        if let Ok((mut spr, mut tf, mut vis)) = sprites.get_mut(ring_e) {
            let ring_col = color_of(if sling.in_deadzone { MOTE } else { ASH })
                .with_alpha(if sling.in_deadzone { 0.85 } else { 0.35 });
            if spr.color != ring_col {
                spr.color = ring_col;
            }
            tf.translation = anchor_scr.round().extend(Z_TEXT - 0.5);
            *vis = Visibility::Inherited;
        }
        if sling.in_deadzone {
            let font = j.body_font.clone();
            let cancel = j.slingshot_cancel.get_or_insert_with(|| {
                let (root, ts) =
                    spawn_text(&mut commands, "Cancel", &font, 12.0, color_of(MOTE), 1.0);
                Floater {
                    root,
                    texts: ts,
                    anchor: None,
                    age: 0.0,
                    max: 0.0,
                    number: None,
                    pop: 0.0,
                    base_scale: 1.0,
                    vel_x: 0.0,
                    self_hit: false,
                    ko: false,
                }
            });
            if let Ok((mut tf, mut vis)) = roots.get_mut(cancel.root) {
                let cap_y = (anchor_scr.y + 24.0).min(rig.view.y * 0.5 - 14.0);
                tf.translation = Vec2::new(anchor_scr.x, cap_y).round().extend(Z_TEXT);
                *vis = Visibility::Inherited;
            }
        } else if let Some(cancel) = &j.slingshot_cancel
            && let Ok((_, mut vis)) = roots.get_mut(cancel.root)
        {
            *vis = Visibility::Hidden;
        }
    } else {
        if let Some(ring_e) = j.slingshot_ring
            && let Ok((_, _, mut vis)) = sprites.get_mut(ring_e)
        {
            *vis = Visibility::Hidden;
        }
        if let Some(cancel) = &j.slingshot_cancel
            && let Ok((_, mut vis)) = roots.get_mut(cancel.root)
        {
            *vis = Visibility::Hidden;
        }
    }

    if fx.juice
        && cfg.local_input
        && !in_paint_mode
        && !crate::play::with_net(|n| n.watching()).unwrap_or(false)
        && !actors.stand_in
        && !pointer.slingshot.is_some_and(|s| s.in_deadzone)
        && actors.turn.is_some_and(|t| {
            t.phase == TurnPhase::Sandbox || (t.phase == TurnPhase::Action && !t.cast_this_turn)
        })
        && let (Some(fraction), Some(w)) = (input.charge(), actors.active())
    {
        let pct = crate::pointer::slingshot_power_u8(fraction);
        let font = j.body_font.clone();
        let readout = j.aim_readout.get_or_insert_with(|| {
            let (root, ts) = spawn_text(&mut commands, "", &font, 16., color_of(AMBER), 1.);
            Floater {
                root,
                texts: ts,
                anchor: None,
                age: 0.,
                max: 0.,
                number: None,
                pop: 0.,
                base_scale: 1.,
                vel_x: 0.,
                self_hit: false,
                ko: false,
            }
        });
        let elevation = elevation_degrees(input.aim);
        set_text(&mut texts, readout, &format!("{elevation}° · {pct}%"));
        if let Ok((_, mut color, _)) = texts.get_mut(readout.texts[4]) {
            color.0 = color_of(if pct == 100 { GOLD_HOT } else { AMBER });
        }
        if let Ok((mut tf, mut vis)) = roots.get_mut(readout.root) {
            let pos = to_screen(px(w.pos));
            tf.translation = aim_label_position(pos, rig.view, ppc)
                .round()
                .extend(Z_TEXT);
            *vis = Visibility::Inherited;
        }
    } else if let Some(readout) = &j.aim_readout
        && let Ok((_, mut vis)) = roots.get_mut(readout.root)
    {
        *vis = Visibility::Hidden;
    }
}

/// Relative to the local horizon, so a high lob reads the same from
/// either team. The sign tells a descending aim from a rising one.
fn elevation_degrees(aim: sim::Angle) -> i32 {
    let folded = (i32::from(aim) + 16384) % 65536 - 32768;
    let rise = 16384 - folded.abs();
    (rise * 90 + rise.signum() * 8192) / 16384
}

pub(crate) fn aim_label_position(actor: Vec2, view: Vec2, ppc: f32) -> Vec2 {
    let x_max = (view.x * 0.5 - 64.).max(0.);
    let y_max = (view.y * 0.5 - 58.).max(0.);
    let offset = (35. * ppc + 20.).max(56.);
    let y = if actor.y + offset > y_max && actor.y > y_max - 36. * ppc {
        actor.y - (20. * ppc + 16.)
    } else {
        actor.y + offset
    };
    Vec2::new(actor.x.clamp(-x_max, x_max), y.clamp(-y_max, y_max))
}

/// Lights for the post pass: flashes, projectiles, the active spell tip, eyes, a few sparks.
fn push_lights(
    j: &mut Juice,
    actors: &Actors,
    tables: &sim::Tables,
    input: &LocalInput,
    dt: f32,
    lights: &mut Lights,
) {
    let l = &j.light;
    j.flashes.retain_mut(|f| {
        f.life -= dt;
        if f.life > 0.0 && lights.0.len() < crate::post::MAX_LIGHTS {
            let frac = (f.life / f.max).clamp(0.0, 1.0);
            lights.0.push(Light {
                cell: f.cell,
                color: f.color * frac.powf(1.35),
                radius: f.radius * (0.75 + 0.25 * frac),
            });
        }
        f.life > 0.0
    });
    if j.flash_next > j.flashes.len() {
        j.flash_next = 0;
    }
    let (rmin, rmax, ps) = l.projectile;
    // The light pass takes no more than this many.
    let room = crate::post::MAX_LIGHTS.saturating_sub(lights.0.len());
    for (i, b) in actors.bodies.iter().take(room).enumerate() {
        let (el, _) = actors.body_style(b, tables);
        let c = el.tip_color();
        let wob = ((j.frame as f32 * 0.4 + i as f32 * 1.7).sin() + 1.0) / 2.0;
        lights.0.push(Light {
            cell: px(b.pos),
            color: linear(c) * ps * 2.1,
            radius: f32::from(rmin) + 4.0 + (f32::from(rmax) - f32::from(rmin)) * wob,
        });
    }
    let active = actors.active().map(|w| w.id);
    let acting_phase = actors.turn.is_none_or(|t| {
        matches!(
            t.phase,
            TurnPhase::TurnIntro | TurnPhase::Action | TurnPhase::Retreat | TurnPhase::Sandbox
        )
    });
    let (tr, ts) = l.wand_tip;
    let (er, es) = l.eyes;
    let live_human_turn = if actors.match_generation > 0 {
        crate::play::with_net(|n| n.human_turn()).unwrap_or(false)
    } else {
        true
    };
    let local_human_turn = crate::sprites::is_local_human_turn(actors, live_human_turn);
    if let Some(wz) = actors
        .artificers
        .iter()
        .find(|w| w.alive && active == Some(w.id))
    {
        let is_local_active = local_human_turn;
        let charge = if is_local_active {
            input.charge().unwrap_or(0.0)
        } else {
            0.0
        };
        let wand_slot = if is_local_active {
            input.wand
        } else {
            actors.cast_spell[usize::from(wz.id.0 % 64)]
        };
        let tip_dir = if is_local_active {
            input.aim_dir
        } else if wz.facing == sim::Facing::Left {
            Vec2::from_angle((-145.0f32).to_radians())
        } else {
            Vec2::from_angle((-35.0f32).to_radians())
        };
        let c = actors.spell_element(wz, wand_slot, tables).tip_color();
        lights.0.push(Light {
            cell: focus_tip(wz, tip_dir),
            color: linear(c) * ts * 1.6 * (1.0 + charge),
            radius: f32::from(tr),
        });
        if acting_phase {
            let seat = usize::from(wz.seat.map_or(wz.team.0, |s| s.0));
            let sc = j
                .seat_colors
                .get(seat % j.seat_colors.len().max(1))
                .copied()
                .unwrap_or(Color::WHITE);
            lights.0.push(Light {
                cell: px(wz.pos) + Vec2::new(0.0, 6.0),
                color: linear(sc) * 0.40,
                radius: 14.0,
            });
        }
    }
    for wz in actors.artificers.iter().filter(|w| w.alive) {
        lights.0.push(Light {
            cell: px(wz.pos) + Vec2::new(0.0, -5.0),
            color: Vec3::new(0.9, 0.75, 0.45) * es * 1.6,
            radius: f32::from(er),
        });
    }
    for p in j.parts.iter().filter(|p| p.glow).take(14) {
        lights.0.push(Light {
            cell: p.pos,
            color: linear(p.color) * 0.65 * (p.life / p.max),
            radius: 8.5,
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AimMark {
    Lead,
    Companion {
        vertical: bool,
    },
    Contact,
    Exit,
    /// The flight goes on from here: only its beginning is drawn.
    Onward,
}

/// Neighbouring dots that share one of [`aim_runs`]' boxes: close enough to follow an arc.
const DOTS_PER_RUN: usize = 4;

thread_local! {
    static AIM_RUNS: std::cell::RefCell<Vec<Rect>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Where the player's aim dots were last drawn, in world coordinates, a few dots to a box.
pub(crate) fn aim_runs() -> Vec<Rect> {
    AIM_RUNS.with(|r| r.borrow().clone())
}

/// A gap this small between the drawn body and the shot's start is not bridged.
const EASE_FROM_PX: i32 = 6;

/// Joins the guide to the body on screen when the shot starts elsewhere. The local player's shot
/// leaves from its predicted place, but its body is drawn at most
/// `play::predict::LEAD_PX` ahead of the room's: in a fast fall the shot starts 30 to 60 px below
/// the feet, and its dots looked like somebody else's. So **the first dots are not exact**: they
/// leave the body and ease onto the true path within its first quarter or six dots, whichever
/// is shorter. The rest is the true path. `gap` is the drawn body minus the shot's start,
/// `every` the points between two dots.
///
/// The whole path stays true where the first part of it bounces, or where a wall lies between an
/// eased point and its true one: a dot is never in a wall, or on the side of it, that the shot
/// never touches.
fn ease_from_body(path: &mut [Px], gap: Px, every: usize, wall: impl Fn(i32, i32) -> bool) {
    let size = gap.x.abs().max(gap.y.abs());
    // Grows from nothing, so that the line does not snap over when the gap passes the limit.
    let part = (2 * (size - EASE_FROM_PX)).clamp(0, size);
    // Up to a stride more than 24 dots' worth is drawn (`aim_marks`).
    let every = every.max(path.len().div_ceil(24));
    let n = (path.len() / 4).min(6 * every);
    if part == 0 || n == 0 {
        return;
    }
    let shift = |i: usize| {
        let left = (n - i) as i32; // ≤ n ≤ 6 strides
        let of = |g: i32| g * part * left / (size * n as i32);
        Px {
            x: of(gap.x),
            y: of(gap.y),
        }
    };
    let head = &path[..n];
    let bounces = head.windows(3).any(|p| {
        let (a, b) = (
            (p[1].x - p[0].x, p[1].y - p[0].y),
            (p[2].x - p[1].x, p[2].y - p[1].y),
        );
        // Gravity only ever turns a shot downwards.
        a.0 * b.0 < 0 || (a.1 > 0 && b.1 < 0)
    });
    let crosses = head.iter().enumerate().any(|(i, p)| {
        let s = shift(i);
        let steps = s.x.abs().max(s.y.abs());
        (1..=steps).any(|k| wall(p.x + s.x * k / steps, p.y + s.y * k / steps))
    });
    if bounces || crosses {
        return;
    }
    for (i, p) in path[..n].iter_mut().enumerate() {
        let s = shift(i);
        (p.x, p.y) = (p.x + s.x, p.y + s.y);
    }
}

/// Gust Wave reaches this far to either side of the aim (`sim::swift`, `GUST_COS`).
const GUST_HALF_ANGLE: f32 = std::f32::consts::FRAC_PI_6;

/// The fan that a Gust Wave fills, and three strokes of wind that run outwards in it. `from` and the marks
/// are in cells with y down, like `way`. `t` in seconds; `None` leaves the strokes where they are.
fn gust_marks(from: Vec2, way: Vec2, range: f32, t: Option<f32>, mut dot: impl FnMut(Vec2, bool)) {
    let at = |angle: f32, far: f32| from + Vec2::from_angle(angle).rotate(way) * far;
    let edge = (range / 9.) as i32;
    for side in [-1., 1.] {
        for i in 1..=edge {
            dot(
                at(side * GUST_HALF_ANGLE, range * i as f32 / edge as f32),
                false,
            );
        }
    }
    for i in -3..=3 {
        dot(at(GUST_HALF_ANGLE * i as f32 / 4., range), false);
    }
    for (i, side) in [-0.55, 0., 0.55].into_iter().enumerate() {
        let part = t.map_or(0.5, |t| (t * 1.1 + i as f32 * 0.37).fract());
        let far = 14. + part * (range - 30.);
        for k in 0..5 {
            dot(at(side * GUST_HALF_ANGLE, far + k as f32 * 2.5), true);
        }
    }
}

/// What a guide was drawn for. While all of this stays the same, only the ground can change it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct AimKey {
    game: u64,
    turn: u32,
    wind: i8,
    slot: u8,
    aim: sim::Angle,
    power: u8,
    /// Where the shot leaves from, which in a Live Trial is ahead of the body in the room.
    from: Px,
    /// Length and end of the short guide, which is traced every frame: wind and ground that change it
    /// change this.
    guide: (usize, Option<Px>),
}

/// Solid ground along a path and as far beside it as a Ball reaches. A few hundred cells, looked up and not
/// simulated.
fn ground_along(path: &[Px], solid: impl Fn(i32, i32) -> bool) -> u64 {
    const BESIDE: i32 = 3;
    let mut print = 0xCBF2_9CE4_8422_2325_u64;
    for p in path {
        for (dx, dy) in [(0, 0), (BESIDE, 0), (-BESIDE, 0), (0, BESIDE), (0, -BESIDE)] {
            print ^= u64::from(solid(p.x + dx, p.y + dy)) + 1;
            print = print.wrapping_mul(0x0100_0000_01B3);
        }
    }
    print
}

/// The whole flight, shown for a moment now and then while nobody presses: the short guide alone was
/// taken for the landing place. Traced once each time, and again only if the ground on its way changes.
#[derive(Default)]
struct Glimpse {
    of: Option<AimKey>,
    still: f32,
    /// The ground that `whole` was traced over, and how long ago.
    traced: Option<(u64, f32)>,
    whole: ShotPreview,
}

impl Glimpse {
    const EVERY: f32 = 3.0;
    const LASTS: f32 = 0.6;
    /// Sand that keeps running along the way asks for no more than this many seconds between two traces.
    const AGAIN: f32 = 0.15;
    /// Far more than any throw takes to come down. The sim ends the rest itself.
    const TICKS: u16 = 900;

    /// The whole flight, if it is on show this frame. `trace` fills it in.
    fn see(
        &mut self,
        key: AimKey,
        dt: f32,
        ground: impl Fn(&[Px]) -> u64,
        trace: impl FnOnce(&mut ShotPreview) -> bool,
    ) -> Option<&ShotPreview> {
        let key = AimKey { turn: 0, wind: 0, ..key };
        if self.of != Some(key) {
            self.of = Some(key);
            (self.still, self.traced) = (0., None);
            return None;
        }
        self.still += dt;
        if self.still % Self::EVERY < Self::EVERY - Self::LASTS {
            self.traced = None;
            return None;
        }
        let old = match &mut self.traced {
            None => true,
            Some((over, ago)) => {
                *ago += dt;
                *ago < 0. && *over != ground(&self.whole.path)
            }
        };
        if old {
            let traced = trace(&mut self.whole);
            self.traced = traced.then(|| (ground(&self.whole.path), 0.));
        }
        self.traced.map(|_| &self.whole)
    }
}

/// What [`aim_arc`] keeps for itself.
#[derive(Default)]
struct Throwing {
    glimpse: Glimpse,
    /// Whether the short guide ends in mid-flight, and for what that was asked.
    onward: Option<(AimKey, bool)>,
}

/// Whether the shot is still flying after `ticks`, from where the guide starts. Only asked for a path with
/// extra points, whose length doesn't say it.
fn outlasts(
    sim: &sim::Sim,
    who: sim::ArtificerId,
    (slot, aim, power): (u8, sim::Angle, u8),
    ticks: u16,
    from: Option<sim::Pose>,
    guide: usize,
) -> bool {
    let mut more = ShotPreview::default();
    if from.is_none() || guide > 0 {
        // The lead alone is enough, one point for each tick.
        let traced = sim.preview_shot(who, slot, aim, power, ticks, &mut more);
        return traced.is_ok() && more.path.len() >= usize::from(ticks);
    }
    // One more tick makes the path longer, unless it had ended.
    let traced = sim.preview_guide_from(who, slot, aim, power, ticks + 1, from, &mut more);
    traced.is_ok() && more.path.len() > guide
}

/// Whether the shot flies on after the `ticks` that `guide` shows. `outlasts` is asked where the extra
/// points that a guide puts into long gaps hide it.
fn flies_on(guide: &ShotPreview, ticks: u16, outlasts: impl FnOnce() -> bool) -> bool {
    let ticks = usize::from(ticks);
    if guide.instant || guide.impact.is_some() || guide.path.len() < ticks {
        return false;
    }
    guide.path.len() == ticks || outlasts()
}

/// Two open chevrons at the end of a guide that stops in mid-flight, pointing along the flight.
fn onward_marks(path: &[Px], size: (u16, u16), marks: &mut Vec<(Vec2, AimMark)>) {
    let Some(&last) = path.last() else { return };
    let before = path[path.len().saturating_sub(5)];
    let way = (px(last) - px(before)).normalize_or_zero();
    let tip = px(last) + way * 3.;
    let max = Vec2::new(f32::from(size.0) - 1., f32::from(size.1) - 1.);
    if way == Vec2::ZERO {
        return;
    }
    // The last dots would run into them.
    marks.retain(|(p, m)| *m != AimMark::Lead || p.distance(tip) > 9.);
    for inset in [0., 5.] {
        for row in -3i32..=3 {
            let p = (tip + way.perp() * row as f32 - way * (inset + row.abs() as f32)).round();
            if p.cmpge(Vec2::ZERO).all() && p.cmple(max).all() {
                marks.push((p, AimMark::Onward));
            }
        }
    }
}

/// Plot the opening volley in cell coordinates. The larger lead dots remain
/// legible even in a five-way scatter. A trigger's later payload is not drawn,
/// except the fall of a Volcano. Where the short prediction window ends is for [`onward_marks`].
fn aim_marks(preview: &ShotPreview, size: (u16, u16), every: u8, marks: &mut Vec<(Vec2, AimMark)>) {
    let every = usize::from(every.max(1));
    let mut path = |points: &[Px], mark: AimMark, stride: usize, limit: usize| {
        let stride = stride.max(points.len().div_ceil(limit));
        let first = stride.min(points.len()).saturating_sub(1);
        for i in (first..points.len()).step_by(stride) {
            let p = px(points[i]);
            let shape = if matches!(mark, AimMark::Companion { .. }) {
                let delta = (p - px(points[i.saturating_sub(1)])).abs();
                AimMark::Companion {
                    vertical: delta.y > delta.x,
                }
            } else {
                mark
            };
            marks.push((p, shape));
        }
    };
    path(
        &preview.path,
        AimMark::Lead,
        if preview.instant { every * 4 } else { every },
        24,
    );
    // A Split of a hundred rays reads as well from sixteen of them, and costs a sixth to draw.
    let skip = preview.extra_paths.len().div_ceil(16).max(1);
    for other in preview.extra_paths.iter().step_by(skip) {
        path(other, AimMark::Companion { vertical: false }, every, 12);
    }
    let Some(impact) = preview.impact else { return };
    if impact.hit != sim::PreviewHit::OutOfBounds {
        let at = px(impact.at);
        for dx in [-1.0, 1.0] {
            for dy in [-1.0, 1.0] {
                let corner = at + Vec2::new(dx, dy) * 3.0;
                for offset in [Vec2::ZERO, Vec2::new(dx, 0.), Vec2::new(0., dy)] {
                    marks.push((corner - offset, AimMark::Contact));
                }
            }
        }
        return;
    }
    // A projectile may still be moving above the sky before the sim culls
    // it. Anchor the two chevrons at the last visible point of the route.
    if size.0 < 16 || size.1 < 16 {
        return;
    }
    let max = Vec2::new(f32::from(size.0) - 1., f32::from(size.1) - 1.);
    let last = preview
        .path
        .iter()
        .rev()
        .map(|p| px(*p))
        .find(|p| p.cmpge(Vec2::ZERO).all() && p.cmple(max).all())
        .unwrap_or_else(|| px(impact.at))
        .clamp(Vec2::ZERO, max);
    let mut tip = last.clamp(Vec2::splat(4.), max - Vec2::splat(4.));
    let horizontal = last.x.min(max.x - last.x) < last.y.min(max.y - last.y);
    let normal = if horizontal {
        if last.x < max.x / 2. {
            tip.x = 1.;
            Vec2::NEG_X
        } else {
            tip.x = max.x - 1.;
            Vec2::X
        }
    } else if last.y < max.y / 2. {
        tip.y = 1.;
        Vec2::NEG_Y
    } else {
        tip.y = max.y - 1.;
        Vec2::Y
    };
    for inset in [0., 4.] {
        for row in -3i32..=3 {
            let delta = normal.perp() * row as f32 - normal * (inset + row.abs() as f32);
            marks.push((tip + delta, AimMark::Exit));
        }
    }
}

/// Render the same launch angles and flight samples as the practice cavern.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn aim_arc(
    rig: Res<CameraRig>,
    cfg: Res<Config>,
    lab: Option<Res<crate::hub::Lab>>,
    data: Res<GameData>,
    actors: Res<Actors>,
    input: Res<LocalInput>,
    pointer: Res<Pointer>,
    paint: Option<Res<crate::paint::PaintState>>,
    source: Res<WorldSource>,
    mut juice: ResMut<Juice>,
    mut batches: ResMut<FxBatches>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut footing: Local<footing::Footing>,
    mut aimed_at: Option<ResMut<crate::ropes::glint::AimedAt>>,
    (time, lesson, mut throwing): (
        Option<Res<Time<Real>>>,
        Option<ResMut<crate::cast_hint::ThrowLesson>>,
        Local<Throwing>,
    ),
    // Reads the lockstep sim in `crate::play`'s thread-local.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let j = &mut *juice;
    let mut dots = Vec::new();
    let mut thrown = false;
    let mut keep_clear = None;
    AIM_RUNS.with(|r| r.borrow_mut().clear());
    let in_match = matches!(&*source, WorldSource::Match(_));
    let deadzone_cancel = pointer.slingshot.is_some_and(|s| s.in_deadzone);
    let in_paint_mode = paint.as_ref().is_some_and(|p| p.paint_mode);
    // Leave the observatory clear when exploring. Practice and live
    // matches still have their full-time guides. A Lab cast reveals its
    // own path as soon as the player charges or begins a slingshot.
    let exploring = lab.as_deref().is_some_and(crate::hub::Lab::active)
        && input.charge().is_none()
        && pointer.slingshot.is_none();
    let can_preview = !exploring
        && cfg.local_input
        && input.spell_armed()
        && !actors.stand_in
        && !deadzone_cancel
        && (!in_match || crate::play::with_net(|n| n.human_turn()).unwrap_or(false));
    let track_ball =
        can_preview && !in_paint_mode && input.charge().is_none() && pointer.slingshot.is_none();
    let show_guide = can_preview
        && actors.turn.is_some_and(|t| {
            t.phase == TurnPhase::Sandbox || (t.phase == TurnPhase::Action && !t.cast_this_turn)
        });
    let mut landing = None;
    // Query the mode before borrowing the match for preview below.
    let click_cast = in_match && show_guide && crate::play::live_match_running();
    // `from`: where the player's own Artificer is drawn ahead of the room, if it is.
    let mut arc = |sim: &sim::Sim, w: &sim::ArtificerView, from: Option<sim::Pose>| {
        // Keep the actual landing in sight during retreat. Starting a new
        // aim always gives the next cast priority over a previous Ball.
        if track_ball {
            landing = sim.flying_warp_guide(w.id);
        }
        if !show_guide {
            return;
        }
        let power = if let Some(c) = input.charge() {
            crate::pointer::slingshot_power_u8(c)
        } else if click_cast
            && !pointer.touch_active()
            && let Some(cursor) = pointer.mouse.pos
        {
            let from = cell_to_world(px(from.map_or(w.pos, |p| p.at)), actors.size);
            crate::input::live_click_power((rig.screen_to_world(cursor) - from).length())
        } else {
            100
        };
        let stroke = paint.as_ref().and_then(|p| p.stroke.as_ref());
        if landing.is_none() && (!in_paint_mode || stroke.is_some()) {
            landing = sim.warp_guide_from(w.id, input.wand, input.aim, power, stroke, from);
        }
        if !cfg.fx.juice {
            return;
        }
        if in_paint_mode {
            return;
        }
        let ticks = (u32::from(j.tune.arc_ms) * 60 / 1000) as u16;
        // A click in a Live Trial throws as far as the cursor is away, and says so by itself.
        let by_distance = click_cast && !pointer.touch_active();
        let shown = sim.preview_guide_from(
            w.id,
            input.wand,
            input.aim,
            power,
            ticks,
            from,
            &mut j.preview,
        );
        if shown.is_ok() {
            thrown = !j.preview.instant;
            let Throwing { glimpse, onward } = &mut *throwing;
            let turn = sim.turn();
            let key = AimKey {
                game: actors.match_generation,
                turn: turn.turn,
                wind: turn.wind,
                slot: input.wand,
                aim: input.aim,
                power,
                from: from.map_or(w.pos, |p| p.at),
                guide: (j.preview.path.len(), j.preview.path.last().copied()),
            };
            let free = input.charge().is_none() && pointer.slingshot.is_none();
            let dt = time.as_ref().map_or(0., |t| t.delta_secs());
            let teaches = lesson.as_ref().is_some_and(|l| l.on()) && thrown && free && !by_distance;
            let solid = |x, y| agent::world::blocks(sim, x, y);
            let whole = if teaches {
                let ground = |path: &[Px]| ground_along(path, solid);
                glimpse.see(key, dt, ground, |whole| {
                    let (ticks, who) = (Glimpse::TICKS, w.id);
                    sim.preview_guide_from(who, input.wand, input.aim, power, ticks, from, whole)
                        .is_ok()
                })
            } else {
                None
            };
            // The landing is already known and stays true.
            if let Some(whole) = whole {
                // Messages keep clear of the short guide, and don't jump when the whole one shows.
                let mut short = Vec::new();
                aim_marks(&j.preview, actors.size, j.tune.arc_every, &mut short);
                keep_clear = Some(short);
                aim_marks(whole, actors.size, j.tune.arc_every, &mut dots);
                return;
            }
            let goes_on = !by_distance
                && match *onward {
                    Some((of, known)) if of == key => known,
                    _ => {
                        let known = flies_on(&j.preview, ticks, || {
                            let shot = (input.wand, input.aim, power);
                            outlasts(sim, w.id, shot, ticks, from, j.preview.path.len())
                        });
                        *onward = Some((key, known));
                        known
                    }
                };
            if let Some(sim::Pose { at: from, .. }) = from {
                let gap = sim::Px {
                    x: w.pos.x - from.x,
                    y: w.pos.y - from.y,
                };
                let every = usize::from(j.tune.arc_every.max(1));
                let every = if j.preview.instant { every * 4 } else { every };
                let wall = |x, y| agent::world::blocks(sim, x, y);
                ease_from_body(&mut j.preview.path, gap, every, wall);
                for path in &mut j.preview.extra_paths {
                    ease_from_body(path, gap, every, wall);
                }
            }
            aim_marks(&j.preview, actors.size, j.tune.arc_every, &mut dots);
            if goes_on {
                onward_marks(&j.preview.path, actors.size, &mut dots);
            }
        }
    };
    if (show_guide || track_ball)
        && let Some(w) = actors.active()
    {
        match &*source {
            WorldSource::Sim { sim, .. } => arc(sim, w, None),
            WorldSource::Match(_) => {
                crate::play::with_net(|n| n.sim().map(|sim| arc(sim, w, n.own_launch(w.id))));
            }
            WorldSource::Synthetic { .. } => {}
        }
    }
    if let Some(mut lesson) = lesson {
        lesson.thrown = thrown;
    }
    if let Some(aimed) = &mut aimed_at {
        aimed.clear();
        let turn = (actors.turn).map(|t| (source.match_generation(), t.turn, t.active_artificer));
        let pulls = input.charge().is_some() || pointer.slingshot.is_some_and(|s| !s.in_deadzone);
        let in_use = aimed.in_use(turn, pointer.mouse.pos, input.aim, pulls);
        if in_match && in_use && !dots.is_empty() && !crate::replay::is_active() {
            aimed.stop = (j.preview.impact)
                .filter(|i| matches!(i.hit, sim::PreviewHit::Terrain(_)))
                .map(|i| i.at);
            if j.preview.instant {
                aimed.ray.extend_from_slice(&j.preview.path);
            }
        }
    }
    // During touch slingshot, tint the forward arc with `#FFF07A` / selected spell accent (§3.3).
    let face = if pointer.slingshot.is_some_and(|s| !s.in_deadzone)
        && let Some(w) = actors.active()
    {
        let tip = actors
            .spell_element(w, input.wand, &data.tables)
            .tip_color();
        let hi = color_of("#FFF07A");
        tip.mix(&hi, 0.45)
    } else {
        color_of(&j.tune.arc_color)
    };
    AIM_RUNS.with(|r| {
        let dots = keep_clear.as_ref().unwrap_or(&dots);
        r.borrow_mut().extend(dots.chunks(DOTS_PER_RUN).map(|run| {
            let mut all = Rect::EMPTY;
            for (p, _) in run {
                all = all.union_point(cell_to_world(*p, actors.size));
            }
            all.inflate(2.)
        }));
    });
    let ink = color_of(INK);
    // Per dot an ink square one cell bigger each side, then the face. All outlines go first so
    // every face draws over every outline (the sprites used z `Z_ARC` and `Z_ARC + 0.01`).
    let arc = &mut batches.arc;
    arc.clear();
    let pale = Color::srgb_u8(139, 240, 235);
    let orange = Color::srgb_u8(255, 147, 73);
    let amber = color_of(AMBER);
    for outline in [true, false] {
        for &(p, mark) in &dots {
            let small = mark != AimMark::Lead;
            // A dash stays distinct from the lead square without relying on colour.
            let size = match mark {
                AimMark::Lead => Vec2::splat(2.0),
                AimMark::Companion { vertical: false } => Vec2::new(3.0, 1.0),
                AimMark::Companion { vertical: true } => Vec2::new(1.0, 3.0),
                AimMark::Contact | AimMark::Exit | AimMark::Onward => Vec2::ONE,
            };
            // Even sizes centre on a pixel corner, odd sizes on a pixel centre.
            let c = cell_to_world(p.round(), actors.size)
                + if small {
                    Vec2::new(0.5, -0.5)
                } else {
                    Vec2::ZERO
                };
            let (sz, col) = if outline {
                (size + Vec2::splat(2.), ink)
            } else {
                let color = match mark {
                    AimMark::Lead => face,
                    AimMark::Companion { .. } => pale,
                    AimMark::Contact => Color::WHITE,
                    AimMark::Exit => orange,
                    AimMark::Onward => amber,
                };
                (size, color)
            };
            arc.push(c, sz, 0.0, col);
        }
    }
    // Swift casts at full power at once, so its fan shows for as long as it is in hand.
    let gusts = cfg.local_input
        && cfg.fx.juice
        && input.swift_armed()
        && !lab.as_deref().is_some_and(crate::hub::Lab::active)
        && !actors.stand_in
        && actors.turn.is_some_and(|t| match t.phase {
            TurnPhase::Sandbox => true,
            TurnPhase::Action => !t.swift_used,
            _ => false,
        })
        && (!in_match || crate::play::with_net(|n| n.human_turn()).unwrap_or(false));
    if gusts
        && let Some(w) = actors.active()
        && let Some(seat) = w.seat
        && let Some(book) = actors.books.get(usize::from(seat.0))
        && let Some(u) = data.tables.utilities.get(usize::from(book.swift.0))
        && u.kind == sim::tables::UtilityKind::Gust
    {
        let way = Vec2::new(input.aim_dir.x, -input.aim_dir.y).normalize_or(Vec2::X);
        let t = (time.as_ref())
            .filter(|_| !cfg.fx.reduced_flash)
            .map(|t| t.elapsed_secs_wrapped());
        let from = px(actors.launch(w));
        gust_marks(from, way, f32::from(u.range), t, |p, wind| {
            let c = cell_to_world(p.round(), actors.size) + Vec2::new(0.5, -0.5);
            arc.push(c, Vec2::splat(3.), 0., ink);
            arc.push(c, Vec2::ONE, 0., if wind { Color::WHITE } else { pale });
        });
    }
    // This stays visible for the owner and spectators after the aim arc disappears.
    let mut marker = |x: i32, y: i32, w: i32, h: i32, rgb: [u8; 3]| {
        let size = Vec2::new(w as f32, h as f32);
        let centre = Vec2::new(x as f32, y as f32) + size * 0.5;
        arc.push(
            cell_to_world(centre, actors.size),
            size,
            0.,
            Color::srgb_u8(rgb[0], rgb[1], rgb[2]),
        );
    };
    // Match and replay already own a coarse snapshot. The local Lab
    // normally has no gas and never casts on its home screen.
    let owned;
    let gas = match &*source {
        WorldSource::Match(m) => m.gas.as_ref(),
        WorldSource::Sim { sim, .. } => {
            owned = sim.gas_snapshot();
            owned.as_ref()
        }
        WorldSource::Synthetic { .. } => None,
    };
    if let Some(gas) = gas {
        crate::phenomena::boundary::cloud(gas, actors.size, cfg.fx.reduced_flash, &mut marker);
    }
    source.for_each_phenomenon(|field| {
        crate::phenomena::draw(field, actors.size, cfg.fx.reduced_flash, &mut marker);
    });
    source.for_each_trigger(|trigger| {
        trigger.draw(actors.size, cfg.fx.reduced_flash, &mut marker);
    });
    let mut labels = crate::fuse::Labels::default();
    source.for_each_fuse(|at, left, total, waits| {
        labels.draw(at, left, total, waits, actors.size, &mut marker);
    });
    if cfg.fx.juice {
        footing.draw(&actors, &source, &data.tables, gas, rig.ppc, &mut marker);
    }
    if let Some(landing) = landing {
        crate::spell_fx::travel::guide(
            landing,
            actors.size,
            cfg.fx.reduced_flash,
            &mut |x, y, w, h, [r, g, b, a]| {
                let size = Vec2::new(w as f32, h as f32);
                let pos = Vec2::new(x as f32, y as f32) + size * 0.5;
                arc.push(
                    cell_to_world(pos, actors.size),
                    size,
                    0.,
                    Color::srgba_u8(r, g, b, a),
                );
            },
        );
    }
    arc.commit(&mut meshes);
}

/// Pure camera-shake + directional-kick offset calculation (in screen pixels).
/// Strictly returns `Vec2::ZERO` whenever `shake_scale <= 0.0`.
#[allow(clippy::too_many_arguments)]
fn compute_shake_offset_px(
    trauma: f32,
    shake_px: f32,
    shake_scale: f32,
    reduced_flash: bool,
    dir: Vec2,
    kick_offset: Vec2,
    t: f32,
    ppc: f32,
) -> Vec2 {
    if shake_scale <= 0.0 || (trauma <= 0.0 && kick_offset == Vec2::ZERO) {
        return Vec2::ZERO;
    }
    let flash_damp = if reduced_flash { 0.38 } else { 1.0 };
    let amp = trauma.max(0.0).powf(1.45) * shake_px * 2.65 * shake_scale * flash_damp;
    let n1 =
        (t * 58.0).sin() * 0.52 + (t * 97.0 + 1.3).sin() * 0.32 + (t * 143.0 + 0.4).sin() * 0.16;
    let n2 = (t * 67.0 + 0.7).sin() * 0.52
        + (t * 113.0 + 2.1).sin() * 0.32
        + (t * 157.0 + 1.9).sin() * 0.16;
    let perp = Vec2::new(-dir.y, dir.x);
    let shake_cells = (dir * n1 + perp * 0.42 * n2) * amp;
    // Whole sim pixels, no rotation; combines high-energy shake + directional camera kick.
    (shake_cells + kick_offset).round() * ppc.max(1.0)
}

fn shake(
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    rig: Res<CameraRig>,
    cam_kick: Res<CameraKick>,
    mut juice: ResMut<Juice>,
    mut cam: Query<&mut Transform, With<ScreenCamera>>,
) {
    let Ok(mut tf) = cam.single_mut() else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let decay = juice.tune.trauma_decay * 0.78;
    juice.trauma = (juice.trauma - decay * dt).max(0.0);
    let off = compute_shake_offset_px(
        juice.trauma,
        juice.tune.shake_px,
        cfg.fx.shake,
        cfg.fx.reduced_flash,
        juice.dir,
        cam_kick.offset,
        time.elapsed_secs(),
        rig.ppc,
    );
    tf.translation.x = off.x;
    tf.translation.y = off.y;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aim_label_is_an_elevation_from_either_side_and_fits_the_viewport() {
        for (angle, expected) in [(0, 0), (16384, 90), (32768, 0), (49152, -90), (65535, 0)] {
            assert_eq!(elevation_degrees(angle), expected);
        }
        for degrees in 0..=90 {
            let a = (degrees * 65536 / 360) as u16;
            assert_eq!(elevation_degrees(a), degrees);
            assert_eq!(elevation_degrees(32768 - a), degrees);
            assert_eq!(elevation_degrees(a.wrapping_neg()), -degrees);
            assert_eq!(elevation_degrees(32768 + a), -degrees);
        }
        for view in [
            Vec2::new(800., 360.),
            Vec2::new(1280., 720.),
            Vec2::splat(16.),
        ] {
            for p in [Vec2::ZERO, view, -view] {
                let point = aim_label_position(p, view, 2.);
                assert!(point.is_finite());
                assert!(point.x.abs() <= (view.x / 2. - 64.).max(0.));
                assert!(point.y.abs() <= (view.y / 2. - 58.).max(0.));
            }
        }
    }

    /// An app with everything the effect systems read, except the world they draw.
    fn fx_app(data: GameData, cfg: Config, view: Vec2) -> App {
        let mut app = App::new();
        app.add_plugins((
            bevy::app::TaskPoolPlugin::default(),
            bevy::asset::AssetPlugin::default(),
            bevy::time::TimePlugin,
        ));
        app.init_asset::<Mesh>();
        app.init_asset::<Image>();
        app.init_asset::<Font>();
        add_fx(&mut app, data, cfg, view);
        app
    }

    /// The effects without their systems, in a page that may have more in it.
    fn add_fx(app: &mut App, data: GameData, cfg: Config, view: Vec2) {
        let r = &data.present.render;
        let mut tones = vec![[Color::BLACK; 3]; 256];
        for m in &data.set.materials {
            let p = &m.render.palette;
            let pick = |i: usize| color_of(p.get(i).or(p.last()).map_or("#444444", |s| s.as_str()));
            tones[usize::from(m.id)] = [pick(0), pick(1), pick(2)];
        }
        let tune = r.juice.clone().unwrap_or_else(default_juice);
        let mut ramp = vec![color_of("#FFF9E0")];
        ramp.extend(tune.ember_ramp.iter().map(|c| color_of(c)));
        let light_cfg = lighting(r);
        let blocks = rain_blockers(&data.set);
        let seat_colors = r.player_colors.iter().map(|c| color_of(c)).collect();

        app.init_asset::<ColorMaterial>();
        app.add_message::<Callout>();
        app.insert_resource(cfg);
        app.insert_resource(data);
        app.insert_resource(SimClock::default());
        let mut actors = Actors::default();
        actors.size = (512, 288);
        app.insert_resource(actors);
        app.insert_resource(CameraRig::for_test(Vec2::ZERO, 2.5, view));
        app.insert_resource(CameraKick::default());
        app.insert_resource(PresentationTimeScale::default());
        app.insert_resource(PostImpact::default());
        app.insert_resource(Lights::default());
        app.insert_resource(FxLoad::default());
        app.init_resource::<hover::HoverGauges>();
        app.insert_resource(LocalInput::default());
        app.insert_resource(Pointer::default());

        let mut j = Juice {
            tune,
            light: light_cfg,
            rng: 0x9E37_79B9,
            trauma: 0.0,
            dir: Vec2::Y,
            frame: 0,
            parts: Vec::new(),
            next: 0,
            sweeps: Default::default(),
            rings: Vec::new(),
            ring_next: 0,
            core_flashes: Vec::new(),
            core_next: 0,
            scorches: Vec::new(),
            scorch_next: 0,
            preview: ShotPreview::default(),
            flashes: Vec::new(),
            flash_next: 0,
            impact_flash_rgb: Vec3::ZERO,
            impact_bloom: 0.0,
            impact_exposure: 0.0,
            chain_blasts: 0,
            chain_timer: 0.0,
            hitstop_cooldown: 0.0,
            slomo_cooldown: 0.0,
            floaters: Vec::new(),
            damage: default(),
            turn: TurnStats::default(),
            spell_of: [0; 64],
            trail: Vec::new(),
            last: Vec::new(),
            floor_watch: Vec::new(),
            retreat: None,
            blocks,
            tones,
            seat_colors,
            colorblind_mode: 0,
            ramp,
            body_font: Handle::default(),
            head_font: Handle::default(),
            hud_callouts: false,
            font_ppc: 0.0,
            you_chevron: Handle::default(),
            you_markers: Vec::new(),
            taken: Vec::new(),
            last_match_gen: 0,
            slingshot_ring_img: Handle::default(),
            slingshot_ring: None,
            slingshot_cancel: None,
            aim_readout: None,
        };
        j.turn.last_cast_ultimate = true;
        app.insert_resource(j);

        {
            let world = app.world_mut();
            let mut meshes = world.remove_resource::<Assets<Mesh>>().unwrap();
            let mut mats = world.remove_resource::<Assets<ColorMaterial>>().unwrap();
            let mut cmds = world.commands();
            let batches = FxBatches {
                parts: QuadBatch::spawn(&mut cmds, &mut meshes, &mut mats, None, Z_PARTICLE),
                tips: QuadBatch::spawn(&mut cmds, &mut meshes, &mut mats, None, Z_TIP),
                dye: QuadBatch::spawn(&mut cmds, &mut meshes, &mut mats, None, Z_DYE),
                core: QuadBatch::spawn(&mut cmds, &mut meshes, &mut mats, None, Z_CORE_FLASH),
                scorch: QuadBatch::spawn(&mut cmds, &mut meshes, &mut mats, None, Z_SCORCH),
                arc: QuadBatch::spawn(&mut cmds, &mut meshes, &mut mats, None, Z_ARC),
            };
            world.insert_resource(meshes);
            world.insert_resource(mats);
            world.insert_resource(batches);
            world.flush();
        }
    }

    /// The operator dropped the "may hit you" warning (2026-12-22): hurting yourself is part of the
    /// game. A shot that falls back on its caster in a real match still gets its guide, and no
    /// bracket, exclamation mark or label.
    #[test]
    fn a_shot_straight_up_in_a_match_shows_its_guide_and_no_warning() {
        const UP: u16 = 16384;
        let mut c = crate::ui_view::core::Core::with_mode(crate::play::Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        for _ in 0..600 {
            let ready = crate::play::with_net(|n| {
                n.human_turn() && n.sim().is_some_and(|s| s.turn().phase == TurnPhase::Action)
            });
            if ready == Some(true) {
                break;
            }
            c.tick(16);
        }
        let mut actors = Actors::default();
        let slot = crate::play::with_net(|n| {
            assert!(n.human_turn(), "the player's turn");
            let sim = n.sim().unwrap();
            actors.size = sim.size();
            actors.turn = Some(sim.turn());
            actors.artificers = sim.artificers();
            actors.active = (actors.artificers.iter())
                .position(|w| Some(w.id) == actors.turn.unwrap().active_artificer);
            // A spell that the league's check still says can hurt its caster.
            let me = actors.active().unwrap().id;
            (0..sim::SLOTS as u8).find(|&slot| {
                let mut path = ShotPreview::default();
                sim.guide_warnings(me, slot, UP, 100, 36, &mut path)
                    .is_ok_and(|w| !w.is_empty())
            })
        })
        .unwrap()
        .expect("a spell that falls back on its caster");

        let cfg = Config::defaults();
        let mut app = fx_app(GameData::load().unwrap(), cfg, Vec2::new(1280., 720.));
        app.insert_resource(actors);
        app.insert_resource(WorldSource::Match(Box::default()));
        let mut input = LocalInput::default();
        (input.aim, input.wand) = (UP, slot);
        app.insert_resource(input);
        let mut draw = Schedule::default();
        draw.add_systems(aim_arc);
        draw.run(app.world_mut());
        let world = app.world_mut();
        assert!(!world.resource::<Juice>().preview.path.is_empty());
        let drawn = world.resource::<FxBatches>().arc.colors();
        assert!(drawn.len() > 6, "the guide's dots: {}", drawn.len());
        for tint in [[255, 102, 69], [228, 143, 93]] {
            let [r, g, b] = tint;
            let tint = Color::srgb_u8(r, g, b).to_linear().to_f32_array();
            assert!(!drawn.contains(&tint), "a warning mark");
        }
        let texts = world.query::<&Text2d>().iter(world).count();
        assert_eq!(texts, 0, "a warning label");
    }

    /// A shot from (100, 100) to the right and a little up, one point per tick.
    fn eased(gap: (i32, i32), len: i32, wall: impl Fn(i32, i32) -> bool) -> (Vec<Px>, Vec<Px>) {
        let path: Vec<Px> = (0..len)
            .map(|i| Px {
                x: 100 + 4 * i,
                y: 100 - i / 2,
            })
            .collect();
        let mut drawn = path.clone();
        let gap = Px { x: gap.0, y: gap.1 };
        ease_from_body(&mut drawn, gap, 4, wall);
        (path, drawn)
    }

    #[test]
    fn the_guide_eases_from_the_body_onto_the_true_path_within_its_first_quarter() {
        for (gap, len) in [
            ((-3, -30), 80),
            ((-3, -60), 80),
            ((5, 40), 400),
            ((0, -60), 21),
        ] {
            let (path, drawn) = eased(gap, len, |_, _| false);
            assert_eq!(drawn[0].y - path[0].y, gap.1, "starts at the body");
            let n = (path.len() / 4).min(6 * path.len().div_ceil(24).max(4));
            assert_eq!(drawn[n..], path[n..], "{gap:?} {len}: the rest is true");
            let off: Vec<i32> = (0..n).map(|i| (drawn[i].y - path[i].y).abs()).collect();
            assert!(off.is_sorted_by(|a, b| a >= b), "{off:?}");
        }
    }

    #[test]
    fn a_gap_that_ordinary_walking_makes_leaves_the_guide_as_it_is() {
        for gap in [(3, 0), (-6, 2), (0, 6), (-6, -6)] {
            let (path, drawn) = eased(gap, 80, |_, _| false);
            assert_eq!(drawn, path, "{gap:?}");
        }
        // Just past it the line bends by a little, not at once by the whole gap.
        let (path, drawn) = eased((0, 7), 80, |_, _| false);
        assert_eq!(drawn[0].y - path[0].y, 2);
    }

    #[test]
    fn an_eased_dot_is_never_in_or_behind_a_wall_that_the_shot_misses() {
        // A ledge between the falling body and its shot, near the start and at the end of the
        // eased part, thin and thick.
        for (x, y, h) in [(100, 80, 1), (100, 60, 30), (140, 88, 1), (150, 85, 4)] {
            let ledge = |cx: i32, cy: i32| (x..x + 30).contains(&cx) && (y..y + h).contains(&cy);
            let (path, drawn) = eased((-3, -60), 80, ledge);
            assert!(path.iter().all(|p| !ledge(p.x, p.y)), "the shot misses it");
            assert_eq!(drawn, path, "{x} {y} {h}");
        }
        // A wall out of the way changes nothing.
        let (path, drawn) = eased((-3, -60), 80, |_, cy| cy > 120);
        assert!(drawn != path);
    }

    #[test]
    fn a_shot_that_bounces_inside_the_eased_part_is_drawn_where_it_bounces() {
        let floor = |_: i32, y: i32| y > 120;
        for mut path in [
            // Down onto the floor and up; into a wall and back.
            (0..80)
                .map(|i| Px {
                    x: 100 + 3 * i,
                    y: 120 - (20 - 4 * i).abs(),
                })
                .collect::<Vec<_>>(),
            (0..80)
                .map(|i| Px {
                    x: 120 - (20i32 - 4 * i).abs(),
                    y: 100,
                })
                .collect(),
        ] {
            let was = path.clone();
            ease_from_body(&mut path, Px { x: 0, y: -40 }, 4, floor);
            assert_eq!(path, was);
        }
    }

    #[test]
    fn aim_marks_show_each_companion_and_bound_long_rays() {
        let mut preview = ShotPreview {
            path: vec![Px { x: 16, y: 50 }; 1024],
            extra_paths: vec![vec![Px { x: 30, y: 25 }; 1024], vec![Px { x: 45, y: 80 }]],
            ..default()
        };
        let mut marks = Vec::new();
        aim_marks(&preview, (512, 288), 4, &mut marks);
        assert!(marks.len() <= 24 + 12 + 1);
        for p in [Vec2::new(30., 25.), Vec2::new(45., 80.)] {
            assert!(marks.contains(&(p, AimMark::Companion { vertical: false })));
        }
        assert!(
            marks
                .iter()
                .all(|(_, m)| matches!(m, AimMark::Lead | AimMark::Companion { .. }))
        );
        preview.impact = Some(sim::PreviewImpact {
            tick: 1,
            at: Px { x: 10, y: 12 },
            hit: sim::PreviewHit::Terrain(sim::MatId(1)),
        });
        marks.clear();
        aim_marks(&preview, (512, 288), 4, &mut marks);
        assert_eq!(
            marks.iter().filter(|(_, m)| *m == AimMark::Contact).count(),
            12
        );
        assert!(marks.iter().all(|(_, m)| *m != AimMark::Exit));

        // The largest Split: the rays shown are spread over all of it.
        preview.impact = None;
        preview.extra_paths = (0..98).map(|x| vec![Px { x, y: 9 }; 40]).collect();
        marks.clear();
        aim_marks(&preview, (512, 288), 4, &mut marks);
        let mut shown: Vec<i32> = (marks.iter())
            .filter(|(_, m)| matches!(m, AimMark::Companion { .. }))
            .map(|(p, _)| p.x as i32)
            .collect();
        shown.dedup();
        assert!((14..=16).contains(&shown.len()), "{shown:?}");
        assert!(shown.windows(2).all(|w| w[1] - w[0] == shown[1] - shown[0]));
        assert!(marks.len() <= 24 + 16 * 12);
    }

    #[test]
    fn the_fan_of_a_gust_covers_what_the_gust_reaches() {
        let from = Vec2::new(100., 100.);
        for way in [Vec2::X, Vec2::NEG_X, Vec2::NEG_Y, Vec2::new(0.6, 0.8)] {
            for t in [None, Some(0.), Some(0.4), Some(7.7)] {
                let (mut edge, mut wind) = (Vec::new(), Vec::new());
                gust_marks(from, way, 70., t, |p, streak| {
                    if streak { &mut wind } else { &mut edge }.push(p - from);
                });
                assert_eq!(wind.len(), 15);
                assert!(edge.len() < 40);
                for d in edge.iter().chain(&wind) {
                    assert!(d.length() <= 70.01, "{d}");
                    assert!(
                        d.normalize().dot(way) >= GUST_HALF_ANGLE.cos() - 1e-3,
                        "{d}"
                    );
                }
                // It is as long and as wide as the sim's own.
                assert!(edge.iter().any(|d| d.length() > 69.));
                let widest = edge
                    .iter()
                    .map(|d| d.normalize().dot(way))
                    .fold(1., f32::min);
                assert!((widest - 14_189. / 16_384.).abs() < 1e-3, "{widest}");
            }
        }
    }

    #[test]
    fn a_guide_that_stops_in_mid_flight_says_that_the_shot_goes_on() {
        let flight = |n: i32| ShotPreview {
            path: (0..n)
                .map(|i| Px {
                    x: 20 + 4 * i,
                    y: 50,
                })
                .collect(),
            ..default()
        };
        let never = || -> bool { panic!("the path itself says it") };
        assert!(flies_on(&flight(36), 36, never));
        // A fuse or an apex ended it in the air.
        assert!(!flies_on(&flight(20), 36, never));
        // A fast Ball has more points than ticks.
        assert!(flies_on(&flight(60), 36, || true));
        assert!(!flies_on(&flight(60), 36, || false));
        let mut ray = flight(200);
        ray.instant = true;
        assert!(!flies_on(&ray, 36, never));
        let mut hit = flight(36);
        hit.impact = Some(sim::PreviewImpact {
            tick: 36,
            at: Px { x: 160, y: 50 },
            hit: sim::PreviewHit::Terrain(sim::MatId(1)),
        });
        assert!(!flies_on(&hit, 36, never), "a bracket stands there");

        let mut marks = Vec::new();
        let path = flight(36).path;
        aim_marks(&flight(36), (512, 288), 4, &mut marks);
        onward_marks(&path, (512, 288), &mut marks);
        let chevrons: Vec<Vec2> = (marks.iter())
            .filter(|(_, m)| *m == AimMark::Onward)
            .map(|(p, _)| *p)
            .collect();
        assert_eq!(chevrons.len(), 14);
        // To the right, at the end of the dots.
        assert!(chevrons.contains(&Vec2::new(163., 50.)));
        assert!(chevrons.iter().all(|p| p.x <= 163. && p.x > 150.));
        assert!(marks.iter().all(|(p, m)| *m != AimMark::Lead || p.x < 155.));
        // Nothing outside the arena.
        marks.clear();
        onward_marks(&path, (162, 52), &mut marks);
        assert!(!marks.is_empty() && marks.iter().all(|(p, _)| p.x <= 161. && p.y <= 51.));
    }

    fn aimed(aim: sim::Angle) -> AimKey {
        AimKey {
            game: 1,
            turn: 4,
            wind: 10,
            slot: 0,
            aim,
            power: 100,
            from: Px { x: 40, y: 160 },
            guide: (36, Some(Px { x: 90, y: 120 })),
        }
    }

    #[test]
    fn the_whole_flight_shows_now_and_then_and_is_traced_once_each_time() {
        let mut glimpse = Glimpse::default();
        let (mut traces, mut shown) = (0, 0);
        for _ in 0..600 {
            let seen = glimpse.see(
                aimed(0),
                0.02,
                |_| 7,
                |_| {
                    traces += 1;
                    true
                },
            );
            shown += usize::from(seen.is_some());
        }
        // 12 seconds: four times 0.6 s.
        assert_eq!(traces, 4);
        assert!((116..=124).contains(&shown), "{shown}");
        // A moving aim never asks.
        for aim in 0..600 {
            let never = |_: &mut ShotPreview| panic!("while the aim moves");
            assert!(glimpse.see(aimed(aim), 0.02, |_| 7, never).is_none());
        }
    }

    /// Passing with the same aim used to leave the arc of the turn before.
    #[test]
    fn the_whole_flight_is_never_that_of_another_wind_turn_or_ground() {
        let key = aimed(0);
        let (turn, wind) = (AimKey { turn: 5, ..key }, AimKey { wind: -3, ..key });
        for other in [turn, wind] {
            let mut glimpse = Glimpse::default();
            while glimpse.see(key, 0.02, |_| 7, |_| true).is_none() {}
            let never = |_: &mut ShotPreview| panic!("not before it has rested again");
            assert!(glimpse.see(other, 0.02, |_| 7, never).is_none());
        }
        // The ground changes once: traced once more, soon. It never rests: a few times, not every frame.
        for (rests, most) in [(true, 2), (false, 5)] {
            let mut glimpse = Glimpse::default();
            let (mut traces, mut frames) = (0, 0);
            for frame in 0..180_u64 {
                let ground = if rests { u64::from(frames > 5) } else { frame };
                let seen = glimpse.see(
                    key,
                    1. / 60.,
                    |_| ground,
                    |_| {
                        traces += 1;
                        true
                    },
                );
                frames += u32::from(seen.is_some());
            }
            assert!(
                frames > 30 && (2..=most).contains(&traces),
                "{traces} in {frames}"
            );
        }
    }

    #[test]
    fn ground_that_comes_or_goes_beside_the_way_counts() {
        let path: Vec<Px> = (0..50).map(|i| Px { x: 4 * i, y: 80 }).collect();
        let free = ground_along(&path, |_, _| false);
        assert_eq!(free, ground_along(&path, |_, y| y > 90), "far from the way");
        assert_ne!(free, ground_along(&path, |x, y| x > 150 && y > 82));
        assert_ne!(free, ground_along(&path, |x, _| x == 100));
    }

    /// In a Live Trial the guide starts ahead of the body in the room. So does the question whether it flies
    /// on: from the other place a wall could be in the way.
    #[test]
    fn a_shot_outlasts_its_guide_from_where_the_guide_starts() {
        let mut c = crate::ui_view::core::Core::with_mode(crate::play::Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.tick(16);
        let (mut asked, mut differ) = (0, 0);
        crate::play::with_net(|n| {
            let sim = n.sim().unwrap();
            let w = sim.artificers()[0];
            // The body stands by the left wall: to the left, only a start from farther right flies far.
            let (x, y) = (w.pos.x, w.pos.y);
            for (x, y) in [
                (x, y),
                (200, 60),
                (200, 110),
                (320, 60),
                (320, 110),
                (430, 60),
                (430, 110),
            ] {
                let at = Px { x, y };
                let from = Some(sim::Pose { at, vx: 0, vy: 0 });
                for slot in 0..sim::SLOTS as u8 {
                    for aim in (0..65_535_u32).step_by(1_024) {
                        let aim = aim as sim::Angle;
                        let trace = |ticks, from| {
                            let mut p = ShotPreview::default();
                            sim.preview_guide_from(w.id, slot, aim, 100, ticks, from, &mut p)
                                .is_ok()
                                .then_some(p)
                        };
                        let Some(guide) = trace(36, from) else {
                            continue;
                        };
                        let says = |from| {
                            flies_on(&guide, 36, || {
                                outlasts(sim, w.id, (slot, aim, 100), 36, from, guide.path.len())
                            })
                        };
                        let truth = trace(200, from).is_some_and(|p| {
                            !p.instant && guide.impact.is_none() && p.path.len() > guide.path.len()
                        });
                        // A path of one point for each tick may have ended in the last one.
                        if guide.path.len() == 36 {
                            continue;
                        }
                        assert_eq!(says(from), truth, "slot {slot} aim {aim} from {at:?}");
                        asked += u32::from(guide.path.len() > 36);
                        differ += u32::from(says(None) != truth);
                    }
                }
            }
        });
        assert!(
            asked > 0 && differ > 0,
            "{asked} fast shots, {differ} wrong from the other place"
        );
    }

    #[test]
    fn exit_chevrons_stay_inside_all_four_bounds_and_follow_the_last_visible_point() {
        for (last, tip) in [
            ((3, 40), (1, 40)),
            ((158, 45), (158, 45)),
            ((29, 0), (29, 1)),
            ((104, 118), (104, 118)),
        ] {
            let preview = ShotPreview {
                path: vec![
                    Px {
                        x: last.0,
                        y: last.1,
                    },
                    Px { x: 70, y: -50 },
                ],
                impact: Some(sim::PreviewImpact {
                    tick: 5,
                    at: Px { x: 80, y: -80 },
                    hit: sim::PreviewHit::OutOfBounds,
                }),
                ..default()
            };
            let mut marks = Vec::new();
            aim_marks(&preview, (160, 120), 4, &mut marks);
            marks.retain(|(_, m)| *m == AimMark::Exit);
            assert_eq!(marks.len(), 14);
            assert!(marks.contains(&(Vec2::new(tip.0 as f32, tip.1 as f32), AimMark::Exit)));
            assert!(
                marks
                    .iter()
                    .all(|(p, _)| (0.0..160.0).contains(&p.x) && (0.0..120.0).contains(&p.y))
            );
        }
    }

    #[test]
    fn builtin_juice_defaults_match_render_ron() {
        let data = GameData::load().unwrap();
        let mut shipped = data.present.render.juice.clone().unwrap();
        // The built-in fallback leaves number colours to `BONE`; everything else must agree.
        shipped.number_colors.clear();
        assert_eq!(shipped, default_juice());
    }

    #[test]
    fn ember_ramp_runs_hot_to_ash() {
        let ramp: Vec<Color> = ["#FFD059", "#FF6A1A", "#2B2E3B"]
            .iter()
            .map(|c| color_of(c))
            .collect();
        assert_eq!(ramp_color(&ramp, 0.0), ramp[0]);
        assert_eq!(ramp_color(&ramp, 0.5), ramp[1]);
        assert_eq!(ramp_color(&ramp, 1.0), ramp[2]);
        assert_eq!(ramp_color(&ramp, 7.0), ramp[2]);
        assert_eq!(ramp_color(&[], 0.3), Color::WHITE);
    }

    /// A page that catches up shows up to 44 ticks of a fight in one frame. The limits every frame
    /// has must hold for it: particles, rings, full blasts and sounds.
    #[test]
    fn a_catch_up_in_a_four_player_fight_stays_within_the_limits_of_one_frame() {
        use ::audio::{AudioCommand, AudioDirector, DirectorConfig, NullBackend};
        let (sim, ticks) = crate::play::tests::a_four_player_fight();
        let weight = |w: &[(sim::TickStats, Vec<SimEvent>)]| w.iter().map(|t| t.1.len()).sum();
        // Most explosions first, which is what the test is about. How the fight goes changes with every new
        // rule and every new bot. It also used to change with the speed of the machine, because parts
        // of the page go by the wall clock: see `a_four_player_fight`.
        let blasts_in = |w: &[(sim::TickStats, Vec<SimEvent>)]| {
            (w.iter().flat_map(|t| &t.1))
                .filter(|e| matches!(e, SimEvent::Explosion { .. }))
                .count()
        };
        let busiest: &[_] = ticks
            .windows(44)
            .max_by_key(|w| -> (usize, usize) { (blasts_in(w), weight(w)) })
            .unwrap();
        let blasts = blasts_in(busiest);
        let events_in = weight(busiest);
        assert!(blasts >= 4, "not a busy fight: {blasts} blasts");

        let audio = content::builtin::files().remove("audio.ron").unwrap();
        let audio = DirectorConfig::from_audio_ron(&audio).unwrap();
        // Shows the same ticks `per_frame` at a time.
        let show = |per_frame: usize| {
            let data = GameData::load().unwrap();
            let mut director = AudioDirector::new(&audio, &data.tables.sfx_classes).unwrap();
            director.set_sim_active(true);
            let mut heard = NullBackend::default();
            let mut app = fx_app(data, Config::defaults(), Vec2::new(1280., 720.));
            app.insert_resource(WorldSource::Sim {
                sim: Box::new(sim.clone()),
                spawns: vec![],
                books: vec![],
            });
            app.world_mut().resource_mut::<Actors>().artificers = sim.artificers();
            let mut draw = Schedule::default();
            draw.add_systems((events, simulate).chain());
            let (mut parts, mut rings, mut sounds, mut slowest) = (0, 0, 0, 0);
            for frame in busiest.chunks(per_frame) {
                {
                    let mut clock = app.world_mut().resource_mut::<SimClock>();
                    clock.hold = 0.0;
                    clock.frame_events = frame.iter().flat_map(|t| t.1.clone()).collect();
                    clock.frame_ticks = frame.to_vec();
                    clock.ticks_last_frame = frame.len() as u32;
                }
                let t0 = std::time::Instant::now();
                draw.run(app.world_mut());
                for (stats, ev) in frame {
                    director.sim_tick(stats, ev);
                }
                slowest = slowest.max(t0.elapsed().as_micros());
                let before = heard.log.len();
                director.drain(&mut heard);
                sounds = sounds.max(
                    (heard.log[before..].iter())
                        .filter(|c| matches!(c, AudioCommand::Play { .. }))
                        .count(),
                );
                director.frame(::audio::View::default());
                let j = app.world().resource::<Juice>();
                parts = parts.max(j.parts.len());
                rings = rings.max(j.rings.len());
                assert!(j.parts.len() <= j.particle_cap() && j.rings.len() <= MAX_RINGS);
                assert!(j.flashes.len() <= MAX_FLASHES);
            }
            println!(
                "BUSY {per_frame} ticks a frame: {events_in} events, {blasts} blasts; at most {parts} particles, {rings} rings, {sounds} sounds started in a frame, slowest frame {slowest} us"
            );
            sounds
        };
        let usual = show(1);
        show(8);
        let burst = show(44);
        assert!(
            usual <= burst && burst <= usize::from(audio.max_voices),
            "{burst} sounds"
        );
    }

    #[test]
    fn a_watcher_sees_an_outlined_damage_number_above_the_player_hit() {
        let (sim, _) = crate::play::tests::a_four_player_fight();
        for view in [
            Vec2::new(1280., 720.),
            Vec2::new(844., 390.),
            Vec2::new(667., 375.),
        ] {
            let mut app = fx_app(GameData::load().unwrap(), Config::defaults(), view);
            app.insert_resource(WorldSource::Sim {
                sim: Box::new(sim.clone()),
                spawns: vec![],
                books: vec![],
            });
            let at = sim::Px { x: 256, y: 144 };
            let victim = {
                let mut actors = app.world_mut().resource_mut::<Actors>();
                actors.match_generation = 1;
                actors.local_seat = None;
                actors.artificers = sim.artificers();
                actors.artificers[0].pos = at;
                actors.artificers[0].id
            };
            app.world_mut().resource_mut::<CameraRig>().ppc = (view.y / 290.).round().max(1.);
            app.world_mut().resource_mut::<SimClock>().frame_events = vec![SimEvent::Damage {
                artificer: victim,
                at,
                amount: 17,
                kind: DamageKind::Impact,
                cause: sim::DamageCause::Hit,
                by: Some(sim::SeatId(1)),
                ticked: false,
            }];
            let mut draw = Schedule::default();
            draw.add_systems((events, simulate).chain());
            draw.run(app.world_mut());
            app.world_mut()
                .resource_mut::<SimClock>()
                .frame_events
                .clear();
            draw.run(app.world_mut());
            let world = app.world();
            let j = world.resource::<Juice>();
            let n = j.floaters.iter().find(|f| f.number.is_some()).unwrap();
            let pos = world.get::<Transform>(n.root).unwrap().translation;
            assert!(pos.y > 0. && pos.y < view.y / 2. && pos.x.abs() < 20.);
            assert_eq!(
                world.get::<Visibility>(n.root),
                Some(&Visibility::Inherited)
            );
            for e in n.texts {
                assert_eq!(world.get::<Text2d>(e).unwrap().0, "-17");
            }
            let ink = |e| world.get::<TextColor>(e).unwrap().0;
            assert_ne!(ink(n.texts[4]), ink(n.texts[0]));
        }
    }

    /// A page that froze can show a knockout after the victim has dropped back in elsewhere. The
    /// effect belongs to where they fell. Without a new life it stays at the drawn body.
    #[test]
    fn a_late_knockout_is_drawn_where_the_victim_fell() {
        for back_in in [true, false] {
            let mut app = fx_app(
                GameData::load().unwrap(),
                Config::defaults(),
                Vec2::new(1280., 720.),
            );
            let (sim, _) = crate::play::tests::a_four_player_fight();
            let mut views = sim.artificers();
            let victim = &mut views[0];
            victim.alive = back_in;
            victim.pos = sim::Px { x: 100, y: 100 };
            let id = victim.id;
            app.insert_resource(WorldSource::Sim {
                sim: Box::new(sim),
                spawns: vec![],
                books: vec![],
            });
            app.world_mut().resource_mut::<Actors>().artificers = views;
            let fell = sim::Px { x: 300, y: 200 };
            app.world_mut().resource_mut::<SimClock>().frame_events = vec![SimEvent::Knockout {
                artificer: id,
                at: fell,
            }];
            let mut draw = Schedule::default();
            draw.add_systems(events);
            draw.run(app.world_mut());
            let j = app.world().resource::<Juice>();
            let at = if back_in {
                px(fell)
            } else {
                px(sim::Px { x: 100, y: 100 })
            };
            assert!(!j.rings.is_empty() && j.rings.iter().all(|r| r.cell == at));
        }
    }

    /// From where the leader fell to over the scorer's head, then the words, then nothing is left.
    #[test]
    fn a_taken_life_flies_to_the_scorer_and_says_so() {
        let view = Vec2::new(1280., 720.);
        let mut app = fx_app(GameData::load().unwrap(), Config::defaults(), view);
        let (sim, _) = crate::play::tests::a_four_player_fight();
        let mut views = sim.artificers();
        views[1].pos = sim::Px { x: 300, y: 120 };
        let (scorer, from) = (views[1].id, views[0].id);
        app.world_mut().resource_mut::<Actors>().artificers = views;
        app.world_mut().resource_mut::<SimClock>().frame_events = vec![SimEvent::LifeTaken {
            artificer: scorer,
            from,
            // Below the arena, as after a fall.
            at: sim::Px { x: 60, y: 400 },
        }];
        let mut draw = Schedule::default();
        draw.add_systems(leader::track);
        let mut path: Vec<Vec2> = Vec::new();
        let mut read = 0;
        for frame in 0..60 {
            let step = std::time::Duration::from_millis(40);
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .update_with_duration(step);
            draw.run(app.world_mut());
            app.world_mut()
                .resource_mut::<SimClock>()
                .frame_events
                .clear();
            let world = app.world_mut();
            let mut squares = world.query::<(&Sprite, &Transform, &Visibility)>();
            let shown = squares
                .iter(world)
                .filter(|(.., v)| **v == Visibility::Visible);
            path.extend(shown.map(|(_, t, _)| t.translation.truncate()));
            let texts: Vec<String> = world
                .query::<&Text2d>()
                .iter(world)
                .map(|t| t.0.clone())
                .collect();
            assert!(
                texts.iter().all(|t| t == leader::WORDS),
                "{frame}: {texts:?}"
            );
            read += usize::from(!texts.is_empty());
        }
        let (first, last) = (path[0], path[path.len() - 1]);
        assert!(first.y > -view.y / 2. && first.x < last.x, "{first} {last}");
        assert!((last.x - (300. - 256.) * 2.5).abs() < 60., "{last}");
        assert!(
            (35..=45).contains(&read),
            "readable for a second and a half: {read}"
        );
        let world = app.world_mut();
        assert!(world.resource::<Juice>().taken.is_empty());
        assert_eq!(world.query::<&Text2d>().iter(world).count(), 0);
        assert_eq!(world.query::<&Sprite>().iter(world).count(), 0);
    }

    /// The plate is drawn once, so its place must go by the size it was drawn at when the camera zooms.
    #[test]
    fn a_plate_keeps_clear_when_the_camera_zooms() {
        let view = Vec2::new(1280., 720.);
        let cutout = 59.;
        for (before, after) in [(3., 1.), (1., 3.)] {
            let mut app = fx_app(GameData::load().unwrap(), Config::defaults(), view);
            app.insert_resource(crate::shell::SafeAreaInsets {
                left: cutout,
                right: 0.,
                top: 0.,
                bottom: 0.,
            });
            let (sim, _) = crate::play::tests::a_four_player_fight();
            let mut views = sim.artificers();
            views[1].pos = sim::Px { x: 300, y: 120 };
            views[3].pos = sim::Px { x: 306, y: 120 };
            let lives = [(1, 0), (3, 2)].map(|(to, from)| SimEvent::LifeTaken {
                artificer: views[to].id,
                from: views[from].id,
                at: sim::Px { x: 310, y: 120 },
            });
            app.world_mut().resource_mut::<Actors>().artificers = views;
            app.world_mut().resource_mut::<SimClock>().frame_events = lives.to_vec();
            let mut draw = Schedule::default();
            draw.add_systems(leader::track);
            let mut zoomed = 0;
            for frame in 0..60 {
                let ppc = if frame < 25 { before } else { after };
                // The scorers stay in the upper left corner of the screen.
                let corner = Vec2::new(view.x, -view.y) * 0.5 / ppc;
                let world = app.world_mut();
                let at = cell_to_world(Vec2::new(300., 120.), world.resource::<Actors>().size);
                world.insert_resource(CameraRig::for_test(at + corner, ppc, view));
                let step = std::time::Duration::from_millis(40);
                world
                    .resource_mut::<Time<Real>>()
                    .update_with_duration(step);
                draw.run(world);
                world.resource_mut::<SimClock>().frame_events.clear();

                let drawn = drawn_plates(world);
                if drawn.is_empty() {
                    continue;
                }
                let what = format!("{before} to {after}, frame {frame}: {drawn:?}");
                assert_eq!(drawn.len(), 2, "{what}");
                zoomed += usize::from(frame >= 25);
                let room =
                    Rect::from_corners(Vec2::new(cutout - view.x * 0.5, -view.y * 0.5), view * 0.5);
                for r in &drawn {
                    assert!(room.contains(r.min) && room.contains(r.max), "{what}");
                }
                assert!(drawn[0].intersect(drawn[1]).is_empty(), "{what}");
                // The damage numbers make way for what is drawn.
                let plates = world.resource::<Juice>().plates();
                for r in &drawn {
                    let near =
                        |p: &Rect| p.min.distance(r.min) < 0.1 && p.max.distance(r.max) < 0.1;
                    assert!(plates.iter().any(near), "{what}, said {plates:?}");
                }
            }
            assert!(zoomed > 25, "{before} to {after}: read for {zoomed} frames");
        }
    }

    /// The display of a Live Trial with six players, laid out, with the effects but without their systems, and
    /// the body of one player.
    fn match_page(
        view: Vec2,
        layout: ui::LayoutMode,
        safe: crate::shell::SafeAreaInsets,
        seat: Option<sim::SeatId>,
    ) -> (App, sim::ArtificerView) {
        use crate::ui_view::layout_check::phone;
        use sim::SeatId;
        use ui::UiAction;
        let who = if seat.is_some() { "player" } else { "watcher" };
        let mut c = crate::ui_view::core::Core::with_mode(crate::play::Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        for _ in 0..600 {
            let there = |n: &mut crate::play::Net| n.sim().is_some();
            if crate::play::with_net(there) == Some(true) {
                break;
            }
            c.tick(16);
        }
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.safe_area = safe;
        let m = &mut c.shell.model;
        let lobby = Box::new(m.room().unwrap().lobby.clone());
        m.update(UiAction::RoomJoined { lobby, seat });
        m.update(UiAction::Watchers(vec!["Moonstone".into()]));
        m.update(UiAction::Transport(ui::TransportState::Relay {
            rtt_ms: 170,
        }));
        let mut facts = Box::new(m.hud_facts().clone());
        facts.phase = Some(TurnPhase::Sandbox);
        facts.live = Some(ui::HudLive {
            lives: 2,
            sudden_death: true,
            input_delay_ms: Some(170),
            ..Default::default()
        });
        facts.artificers = (0..6)
            .map(|i| ui::HudArtificer {
                id: ArtificerId(i),
                team: sim::TeamId(i),
                seat: Some(SeatId(i)),
                is_local: seat == Some(SeatId(i)),
                name: format!("P{} Tactical", i + 1),
                lives: Some(2),
                leads: i == 1,
                hp: 100,
                hover: 100,
                stain: None,
                danger: false,
                is_active: false,
                down: false,
            })
            .collect();
        m.update(UiAction::HudFacts(facts));
        let sim = crate::play::with_net(|n| n.sim().unwrap().clone()).unwrap();
        crate::ui_view::core::with(|core| *core = c);
        let body = sim.artificers()[0];
        let mut app = phone(view, safe);
        for _ in 0..4 {
            app.update();
        }
        // In a second film they stood behind these two and the top bar.
        crate::ui_view::core::with(|c| {
            for id in [
                ui::ids::BTN_HUD_WATCHERS,
                ui::ids::HUD_NET_TRANSPORT,
                ui::ids::HUD_TIMER_TURN,
            ] {
                let id = id.id();
                assert!(c.bounds.contains_key(&id), "{who} {view}: no {id:?}");
            }
        });
        add_fx(
            &mut app,
            GameData::load().unwrap(),
            Config::defaults(),
            view,
        );
        let ppc = (view / Vec2::new(512., 288.)).min_element();
        app.insert_resource(CameraRig::for_test(Vec2::ZERO, ppc, view));
        app.insert_resource(WorldSource::Sim {
            sim: Box::new(sim),
            spawns: vec![],
            books: vec![],
        });
        (app, body)
    }

    /// Everything the page draws over the arena, whoever knows about it. Centred, y up.
    fn drawn_panels(app: &mut App, view: Vec2) -> Vec<Rect> {
        use bevy::ui::{ComputedNode, UiGlobalTransform};
        let mut nodes = app.world_mut().query::<(
            &ComputedNode,
            &UiGlobalTransform,
            &InheritedVisibility,
            Option<&BackgroundColor>,
            Has<Text>,
            Has<ImageNode>,
        )>();
        (nodes.iter(app.world()))
            .filter(|(n, _, shown, ground, text, image)| {
                let ground = ground.is_some_and(|c| c.0.alpha() > 0.05);
                shown.get() && !n.is_empty() && (ground || *text || *image)
            })
            .map(|(n, xf, ..)| Rect::from_center_size(xf.translation, n.size()))
            // The frame around the whole screen.
            .filter(|r| r.width() < view.x * 0.9 || r.height() < view.y * 0.9)
            .map(|r| Rect {
                min: Vec2::new(r.min.x - view.x / 2., view.y / 2. - r.max.y),
                max: Vec2::new(r.max.x - view.x / 2., view.y / 2. - r.min.y),
            })
            .collect()
    }

    /// The plates of "Stole a life" on the screen, their frames included. Centred, y up.
    fn drawn_plates(world: &mut World) -> Vec<Rect> {
        let mut roots = world.query::<(&Transform, &Visibility, &Children)>();
        let mut parts = world.query::<(&Sprite, &Transform)>();
        let world = &*world;
        // Hidden in the frame they are spawned in.
        let shown = roots
            .iter(world)
            .filter(|(_, shown, _)| **shown != Visibility::Hidden);
        shown
            .filter_map(|(root, _, children)| {
                let of_plate = children.iter().filter_map(|c| parts.get(world, c).ok());
                of_plate
                    .filter_map(|(s, tf)| {
                        let at = (root.translation + tf.translation).truncate();
                        Some(Rect::from_center_size(at, s.custom_size?))
                    })
                    .reduce(|a, b| a.union(b))
            })
            .collect()
    }

    /// A display is rebuilt when somebody falls, returns or catches fire, and has no size until the layout has
    /// run. In a filmed match the plate went under "Power" and the top bar for that one picture.
    #[test]
    fn a_plate_keeps_clear_while_the_display_is_rebuilt() {
        use bevy::app::MainScheduleOrder;
        use bevy::ecs::schedule::ScheduleLabel;
        use bevy::time::TimeUpdateStrategy;
        use sim::SeatId;
        use ui::{LayoutMode, UiAction};
        /// As in the game: after the display is rebuilt, before it is laid out.
        #[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
        struct Effects;
        // As the words appear, once alone, twice in a row.
        const REBUILT: [usize; 6] = [17, 18, 19, 26, 34, 35];
        let mut faults = Vec::new();
        for (view, layout) in [
            (Vec2::new(1280., 720.), LayoutMode::Desktop),
            (Vec2::new(667., 375.), LayoutMode::CompactTouch),
        ] {
            for seat in [Some(SeatId(0)), None] {
                let (mut app, body) = match_page(view, layout, default(), seat);
                app.init_schedule(Effects);
                app.world_mut()
                    .resource_mut::<MainScheduleOrder>()
                    .insert_after(Update, Effects);
                app.add_systems(Effects, leader::track);
                app.insert_resource(TimeUpdateStrategy::ManualDuration(
                    std::time::Duration::from_millis(40),
                ));
                let nodes = |app: &mut App| {
                    let world = app.world_mut();
                    let mut all = world.query_filtered::<Entity, With<bevy::ui::ComputedNode>>();
                    all.iter(world).collect::<std::collections::BTreeSet<_>>()
                };
                for (scene, x, y) in [
                    ("top bar", 256, 14),
                    ("low in the middle", 256, 268),
                    ("players", 12, 40),
                ] {
                    let what = format!("{seat:?} {view}, {scene}");
                    let pos = Px { x, y };
                    app.world_mut().resource_mut::<Actors>().artificers = (0..2)
                        .map(|i| sim::ArtificerView {
                            id: ArtificerId(i),
                            seat: Some(SeatId(i)),
                            pos,
                            ..body
                        })
                        .collect();
                    app.world_mut().resource_mut::<SimClock>().frame_events =
                        vec![SimEvent::LifeTaken {
                            artificer: ArtificerId(0),
                            from: ArtificerId(1),
                            at: pos,
                        }];
                    let mut read = 0;
                    for frame in 0..62 {
                        let rebuilt = REBUILT.contains(&frame);
                        if rebuilt {
                            crate::ui_view::core::with(|c| {
                                let m = &mut c.shell.model;
                                let mut facts = Box::new(m.hud_facts().clone());
                                let hp = &mut facts.artificers[3].hp;
                                *hp = if *hp == 100 { 0 } else { 100 };
                                m.update(UiAction::HudFacts(facts));
                            });
                        }
                        let before = nodes(&mut app);
                        app.update();
                        app.world_mut()
                            .resource_mut::<SimClock>()
                            .frame_events
                            .clear();
                        let gone = before.difference(&nodes(&mut app)).count();
                        assert_eq!(gone > 20, rebuilt, "{what}, frame {frame}: {gone} gone");
                        let panels = drawn_panels(&mut app, view);
                        for plate in drawn_plates(app.world_mut()) {
                            read += 1;
                            for p in &panels {
                                let both = plate.intersect(*p);
                                if both.width() > 0.5 && both.height() > 0.5 {
                                    faults
                                        .push(format!("{what}, frame {frame}: {p:?} on {plate:?}"));
                                }
                            }
                        }
                    }
                    assert!((35..=45).contains(&read), "{what}: read for {read} frames");
                }
            }
        }
        assert!(faults.is_empty(), "{}: {faults:#?}", faults.len());
    }

    /// In a filmed match a red "-14 KO!" ran through the words, and once they stood behind the spell bar. Here the
    /// real display is laid out for a player and a watcher, and whatever it draws must leave the words whole.
    #[test]
    fn stole_a_life_stands_whole_beside_the_display_and_every_number() {
        use sim::SeatId;
        use ui::LayoutMode;
        // Who scores and where the victims fall, in cells of the 512 by 288 arena.
        type Scene = (&'static str, &'static [((i32, i32), (i32, i32))]);
        const SCENES: [Scene; 11] = [
            ("beside the victim", &[((300, 150), (312, 150))]),
            (
                "two at once",
                &[((300, 150), (312, 150)), ((318, 154), (290, 150))],
            ),
            ("low in the middle", &[((256, 268), (268, 268))]),
            (
                "two low",
                &[((250, 268), (240, 268)), ((262, 268), (275, 268))],
            ),
            ("left edge", &[((5, 160), (16, 160))]),
            ("right edge", &[((507, 160), (496, 160))]),
            ("top edge", &[((256, 14), (266, 14))]),
            ("lower left", &[((12, 270), (24, 270))]),
            ("upper right", &[((500, 20), (490, 20))]),
            ("under the relay line", &[((452, 52), (440, 52))]),
            ("top, off the middle", &[((330, 18), (342, 18))]),
        ];
        let mut faults = Vec::new();
        let (mut looks, mut low) = (0, 0);
        for (view, layout) in [
            (Vec2::new(1280., 720.), LayoutMode::Desktop),
            (Vec2::new(667., 375.), LayoutMode::CompactTouch),
            (Vec2::new(640., 360.), LayoutMode::CompactTouch),
        ] {
            for side in [0., 59.] {
                for seat in [Some(SeatId(0)), None] {
                    let who = if seat.is_some() { "player" } else { "watcher" };
                    let safe = crate::shell::SafeAreaInsets {
                        left: side,
                        right: side,
                        bottom: if side > 0. { 16. } else { 0. },
                        top: 0.,
                    };
                    let (mut app, body) = match_page(view, layout, safe, seat);
                    let panels = drawn_panels(&mut app, view);
                    assert!(panels.len() > 8, "{who} at {view}: {}", panels.len());

                    let ppc = app.world().resource::<CameraRig>().ppc;
                    let mut draw = Schedule::default();
                    draw.add_systems((events, leader::track, simulate, damage::draw).chain());
                    for (scene, lives) in SCENES {
                        for ticked in [false, true] {
                            let what =
                                format!("{who} {view} cutout {side}, {scene}, ticked {ticked}");
                            app.world_mut().resource_mut::<Actors>().artificers = (lives.iter())
                                .flat_map(|(scorer, victim)| [scorer, victim])
                                .enumerate()
                                .map(|(i, at)| sim::ArtificerView {
                                    id: ArtificerId(i as u8),
                                    seat: Some(SeatId(i as u8)),
                                    pos: Px { x: at.0, y: at.1 },
                                    ..body
                                })
                                .collect();
                            let mut read = 0;
                            for frame in 0..62 {
                                // The victim beside the scorer is hit again and again.
                                let mut now = Vec::new();
                                for (i, (_, victim)) in lives.iter().enumerate() {
                                    let (scorer, id) =
                                        (ArtificerId(2 * i as u8), ArtificerId(2 * i as u8 + 1));
                                    let at = Px {
                                        x: victim.0,
                                        y: victim.1,
                                    };
                                    if [0, 14, 26, 38].contains(&frame) {
                                        now.push(SimEvent::Damage {
                                            artificer: id,
                                            amount: 14,
                                            kind: DamageKind::Burn,
                                            at,
                                            cause: sim::DamageCause::Hit,
                                            by: Some(SeatId(scorer.0)),
                                            ticked,
                                        });
                                        now.push(SimEvent::Knockout { artificer: id, at });
                                    }
                                    if frame == 0 {
                                        now.push(SimEvent::LifeTaken {
                                            artificer: scorer,
                                            from: id,
                                            at,
                                        });
                                    }
                                }
                                let world = app.world_mut();
                                let mut clock = world.resource_mut::<SimClock>();
                                clock.frame_events.clone_from(&now);
                                let mut stats = sim::TickStats::default();
                                stats.damage_tick = !now.is_empty();
                                clock.frame_ticks = vec![(stats, now)];
                                let step = std::time::Duration::from_millis(40);
                                world
                                    .resource_mut::<Time<Real>>()
                                    .update_with_duration(step);
                                draw.run(world);

                                // Words, with a plate if they have one, and numbers.
                                let mut words: Vec<(Rect, f32)> = Vec::new();
                                let mut numbers: Vec<(Rect, f32)> = Vec::new();
                                let mut roots =
                                    world.query::<(&Transform, &Visibility, &Children)>();
                                let mut texts = world.query::<(&Text2d, &TextFont)>();
                                let mut sprites =
                                    world.query::<(&Sprite, &Transform, Option<&ChildOf>)>();
                                let world = &*world;
                                for (tf, shown, children) in roots.iter(world) {
                                    let Some((text, font)) =
                                        children.iter().find_map(|c| texts.get(world, c).ok())
                                    else {
                                        continue;
                                    };
                                    if *shown == Visibility::Hidden {
                                        continue; // spawned this frame
                                    }
                                    let FontSize::Px(px) = font.font_size else {
                                        panic!("{:?}", font.font_size)
                                    };
                                    let px = px * tf.scale.x;
                                    let chars = text.0.chars().count() as f32;
                                    let at = tf.translation.truncate();
                                    let mut r = Rect::from_center_size(
                                        at,
                                        Vec2::new(chars * 0.42, 0.7) * px,
                                    );
                                    if text.0 == leader::WORDS {
                                        for c in children.iter() {
                                            let Ok((part, tf, _)) = sprites.get(world, c) else {
                                                continue;
                                            };
                                            if let Some(size) = part.custom_size {
                                                let at = at + tf.translation.truncate();
                                                r = r.union(Rect::from_center_size(at, size));
                                            }
                                        }
                                        words.push((r, tf.translation.z));
                                    } else if text.0.starts_with('-') {
                                        numbers.push((r, tf.translation.z));
                                    }
                                }
                                let images = world.resource::<Assets<Image>>();
                                for (s, tf, parent) in sprites.iter(world) {
                                    let chip = parent.is_none() && tf.translation.z == Z_TEXT - 1.;
                                    if let Some(i) = images.get(&s.image).filter(|_| chip) {
                                        let size = i.size_f32() * tf.scale.truncate();
                                        let at = tf.translation.truncate();
                                        numbers.push((
                                            Rect::from_center_size(at, size),
                                            tf.translation.z,
                                        ));
                                    }
                                }
                                read += usize::from(words.len() == lives.len());
                                for (i, &(r, z)) in words.iter().enumerate() {
                                    looks += 1;
                                    let mut fault = |by: &str, o: Rect| {
                                        let both = r.intersect(o);
                                        if both.width() > 0.5 && both.height() > 0.5 {
                                            faults.push((
                                                format!("{what}: {by}"),
                                                format!("frame {frame}, {o:?} on {r:?}"),
                                            ));
                                        }
                                    };
                                    panels.iter().for_each(|&p| fault("panel", p));
                                    for &(n, below) in &numbers {
                                        fault("number", n);
                                        if z <= below {
                                            low += 1;
                                        }
                                    }
                                    for &(other, _) in &words[i + 1..] {
                                        fault("words", other);
                                    }
                                    let room = view / 2. - Vec2::new(side, 0.);
                                    if r.min.x < -room.x
                                        || r.max.x > room.x
                                        || r.min.y < -room.y + safe.bottom
                                        || r.max.y > room.y
                                    {
                                        faults.push((
                                            format!("{what}: cut off"),
                                            format!("frame {frame}, {r:?}"),
                                        ));
                                    }
                                    // Still at one of the scorers: no further than the bar is high.
                                    let near = lives.iter().map(|(at, _)| {
                                        let cell = Vec2::new(at.0 as f32, at.1 as f32 - 27.);
                                        let head = cell_to_world(cell, (512, 288)) * ppc;
                                        head.distance(head.clamp(r.min, r.max))
                                    });
                                    let near = near.min_by(f32::total_cmp).unwrap();
                                    if near > 150. {
                                        faults.push((
                                            format!("{what}: far away"),
                                            format!("frame {frame}, {near} px, {r:?}"),
                                        ));
                                    }
                                }
                            }
                            if read < 35 {
                                faults
                                    .push((format!("{what}: too short"), format!("{read} frames")));
                            }
                        }
                    }
                }
            }
        }
        let mut kinds = std::collections::BTreeMap::new();
        for (kind, detail) in &faults {
            kinds.entry(kind).or_insert((0, detail)).0 += 1;
        }
        let list: Vec<_> = kinds
            .iter()
            .map(|(k, (n, d))| format!("{n} x {k}, {d}"))
            .collect();
        println!("{looks} looks, {} faults, {low} not on top", faults.len());
        assert!(
            faults.is_empty() && low == 0,
            "{low} not on top\n{}",
            list.join("\n")
        );
    }

    #[test]
    fn particles_are_a_ring_buffer_at_the_cap() {
        let data = GameData::load().unwrap();
        let mut tune = default_juice();
        tune.particle_cap = 16;
        let mut j = Juice {
            tune,
            light: lighting(&data.present.render),
            rng: 1,
            trauma: 0.0,
            dir: Vec2::Y,
            frame: 0,
            parts: Vec::new(),
            next: 0,
            sweeps: Default::default(),
            rings: Vec::new(),
            ring_next: 0,
            core_flashes: Vec::new(),
            core_next: 0,
            scorches: Vec::new(),
            scorch_next: 0,
            preview: ShotPreview::default(),
            flashes: Vec::new(),
            flash_next: 0,
            impact_flash_rgb: Vec3::ZERO,
            impact_bloom: 0.0,
            impact_exposure: 0.0,
            chain_blasts: 0,
            chain_timer: 0.0,
            hitstop_cooldown: 0.0,
            slomo_cooldown: 0.0,
            floaters: Vec::new(),
            damage: default(),
            turn: TurnStats::default(),
            spell_of: [0; 64],
            trail: Vec::new(),
            last: Vec::new(),
            floor_watch: Vec::new(),
            retreat: None,
            blocks: [false; 256],
            tones: Vec::new(),
            seat_colors: Vec::new(),
            colorblind_mode: 0,
            ramp: Vec::new(),
            body_font: Handle::default(),
            head_font: Handle::default(),
            hud_callouts: false,
            font_ppc: 0.0,
            you_chevron: Handle::default(),
            you_markers: Vec::new(),
            taken: Vec::new(),
            last_match_gen: 0,
            slingshot_ring_img: Handle::default(),
            slingshot_ring: None,
            slingshot_cancel: None,
            aim_readout: None,
        };
        j.burst(
            Vec2::ZERO,
            40,
            (1.0, 2.0),
            0.0,
            (1.0, 1.0),
            &[Color::WHITE],
            false,
            0.0,
        );
        assert_eq!(j.parts.len(), 16);
        // The newest burst overwrote the oldest slots.
        j.burst(
            Vec2::splat(9.0),
            1,
            (0.0, 0.0),
            0.0,
            (1.0, 1.0),
            &[Color::BLACK],
            false,
            0.0,
        );
        assert_eq!(j.parts.len(), 16);
        assert!(j.parts.iter().filter(|p| p.color == Color::BLACK).count() == 1);
        // Kicks saturate at 1.
        j.kick(0.7, None, Vec2::ZERO);
        j.kick(0.7, Some(Vec2::new(10.0, 0.0)), Vec2::ZERO);
        assert_eq!(j.trauma, 1.0);
        assert_eq!(j.dir, Vec2::new(-1.0, 0.0));

        // A seek into an earlier scene during a burst used to leave future
        // sparks, exposure and knockback over the newly restored arena.
        j.impact_bloom = 0.9;
        j.impact_exposure = 0.7;
        j.chain_blasts = 156;
        j.hitstop_cooldown = 0.5;
        j.trail.push((sim::BodyId(9), Vec2::ONE));
        let cap = j.parts.capacity();
        j.clear_world_effects(|_| panic!("no text entities"));
        assert!(j.parts.is_empty() && j.trail.is_empty());
        assert_eq!(j.parts.capacity(), cap);
        assert_eq!((j.next, j.chain_blasts), (0, 0));
        assert_eq!(
            (
                j.trauma,
                j.impact_bloom,
                j.impact_exposure,
                j.hitstop_cooldown
            ),
            (0., 0., 0., 0.)
        );
    }

    #[test]
    fn you_chevron_has_ink_outline_and_triangle_fill() {
        let img = you_chevron_image();
        let data = img.data.as_ref().expect("image bytes");
        assert_eq!(data.len(), 7 * 5 * 4);
        let fill_px = data
            .chunks_exact(4)
            .filter(|c| *c == [255, 255, 255, 255])
            .count();
        assert_eq!(fill_px, 9); // 5 + 3 + 1 downward triangle
    }

    #[test]
    fn slingshot_ring_has_16px_radius_pixels() {
        let img = slingshot_ring_image();
        let data = img.data.as_ref().expect("image bytes");
        assert_eq!(data.len(), 36 * 36 * 4);
        let ring_px = data
            .chunks_exact(4)
            .filter(|c| *c == [255, 255, 255, 255])
            .count();
        assert!(
            ring_px > 60 && ring_px < 260,
            "expected crisp ring, got {ring_px} px"
        );
    }

    #[test]
    fn blast_trauma_and_kick_scale_nonlinearly_with_radius_chains_and_ultimates() {
        let small = blast_trauma(6, 1, false);
        let bomb = blast_trauma(11, 1, false);
        let chain = blast_trauma(11, 4, false);
        let ult = blast_trauma(11, 1, true);
        assert!(bomb > small, "bomb {bomb} should exceed small {small}");
        assert!(chain > bomb, "chain {chain} should exceed single {bomb}");
        assert!(ult > bomb, "ultimate {ult} should exceed standard {bomb}");
        assert!(ult <= 1.0);

        let k_small = blast_camera_kick_cells(6, 1, false);
        let k_bomb = blast_camera_kick_cells(11, 1, false);
        let k_ult = blast_camera_kick_cells(11, 1, true);
        assert!(k_bomb > k_small);
        assert!(k_ult > k_bomb);
    }

    #[test]
    fn sustained_blast_chain_tapers_trauma_and_kick_without_muting_initial_hit() {
        // Initial hit and early chain keep full punch.
        assert_eq!(blast_chain_shake_scale(1), 1.0);
        assert_eq!(blast_chain_shake_scale(2), 1.0);
        assert!(blast_chain_shake_scale(3) < 1.0);
        assert!(blast_chain_shake_scale(12) <= 0.20);

        let data = GameData::load().unwrap();
        let mut j = Juice {
            tune: default_juice(),
            light: lighting(&data.present.render),
            rng: 1,
            trauma: 0.0,
            dir: Vec2::Y,
            frame: 0,
            parts: Vec::new(),
            next: 0,
            sweeps: Default::default(),
            rings: Vec::new(),
            ring_next: 0,
            core_flashes: Vec::new(),
            core_next: 0,
            scorches: Vec::new(),
            scorch_next: 0,
            preview: ShotPreview::default(),
            flashes: Vec::new(),
            flash_next: 0,
            impact_flash_rgb: Vec3::ZERO,
            impact_bloom: 0.0,
            impact_exposure: 0.0,
            chain_blasts: 0,
            chain_timer: 0.0,
            hitstop_cooldown: 0.0,
            slomo_cooldown: 0.0,
            floaters: Vec::new(),
            damage: default(),
            turn: TurnStats::default(),
            spell_of: [0; 64],
            trail: Vec::new(),
            last: Vec::new(),
            floor_watch: Vec::new(),
            retreat: None,
            blocks: [false; 256],
            tones: Vec::new(),
            seat_colors: Vec::new(),
            colorblind_mode: 0,
            ramp: Vec::new(),
            body_font: Handle::default(),
            head_font: Handle::default(),
            hud_callouts: false,
            font_ppc: 0.0,
            you_chevron: Handle::default(),
            you_markers: Vec::new(),
            taken: Vec::new(),
            last_match_gen: 0,
            slingshot_ring_img: Handle::default(),
            slingshot_ring: None,
            slingshot_cancel: None,
            aim_readout: None,
        };
        let decay = j.tune.trauma_decay * 0.78;
        // Blast 1 (initial Ultimate monolith hit) reaches full peak trauma.
        j.kick_blast(
            blast_trauma(14, 1, true),
            1,
            Some(Vec2::ZERO),
            Vec2::X * 20.0,
        );
        assert_eq!(j.trauma, 1.0);
        // Simulate 25 chained gunpowder blasts spaced 0.1s apart (2.5s total).
        for chain_n in 2..=25u32 {
            j.trauma = (j.trauma - decay * 0.1).max(0.0);
            j.kick_blast(
                blast_trauma(12, chain_n, true),
                chain_n,
                Some(Vec2::ZERO),
                Vec2::X * 20.0,
            );
        }
        assert!(
            j.trauma <= blast_chain_trauma_cap(25),
            "sustained chain must settle to readable rumble cap, got {}",
            j.trauma
        );
        // Repeated camera kick impulse shrinks sharply compared to the opening blast.
        let opening_kick = blast_camera_kick_cells(14, 1, true) * blast_chain_shake_scale(1);
        let late_kick = blast_camera_kick_cells(12, 20, true) * blast_chain_shake_scale(20);
        assert!(
            late_kick < opening_kick * 0.25,
            "late kick {late_kick} should taper well below opening {opening_kick}"
        );
    }

    #[test]
    fn reduced_flash_clamps_screen_flash_bloom_and_hitstop() {
        let full = clamp_post_impact(Vec3::new(0.28, 0.18, 0.08), 1.3, 0.55, false);
        let clamped = clamp_post_impact(Vec3::new(0.28, 0.18, 0.08), 1.3, 0.55, true);
        assert!(full.flash_rgb.x > 0.10);
        assert!(full.bloom_boost > 1.0);
        assert_eq!(clamped.flash_rgb, Vec3::ZERO);
        assert!(clamped.bloom_boost <= 0.15);
        assert!(clamped.exposure_boost <= 0.05);

        let hs_full = blast_hitstop_ms(12, 3, true, false);
        let hs_reduced = blast_hitstop_ms(12, 3, true, true);
        assert!((60..=75).contains(&hs_full));
        assert!(hs_reduced <= 32);
    }

    #[test]
    fn screen_shake_zero_percent_strictly_zeros_shake_and_kick() {
        let nonzero = compute_shake_offset_px(
            0.95,
            6.0,
            1.0,
            false,
            Vec2::X,
            Vec2::new(4.0, -2.0),
            0.37,
            2.0,
        );
        assert_ne!(nonzero, Vec2::ZERO);

        let zeroed = compute_shake_offset_px(
            0.95,
            6.0,
            0.0,
            false,
            Vec2::X,
            Vec2::new(4.0, -2.0),
            0.37,
            2.0,
        );
        assert_eq!(zeroed, Vec2::ZERO);
    }

    #[test]
    fn presentation_slow_mo_dilates_and_recovers_and_respects_disable() {
        let mut ts = PresentationTimeScale::default();
        assert_eq!(ts.scale, 1.0);
        ts.trigger(0.50, 0.30, true);
        assert!((ts.scale - 0.50).abs() < 1e-4);
        // After full duration, recovers smoothly to 1.0.
        for _ in 0..25 {
            ts.step(1.0 / 60.0, true);
        }
        assert_eq!(ts.scale, 1.0);

        // Disabled (e.g. reduced_flash or hitstop off) stays strictly at 1.0.
        ts.trigger(0.45, 0.40, false);
        assert_eq!(ts.scale, 1.0);
    }

    #[test]
    fn scorch_and_particle_pools_stay_bounded_under_heavy_chains() {
        let data = GameData::load().unwrap();
        let tune = default_juice(); // particle_cap = 512 → bounded cap 1024
        let mut j = Juice {
            tune,
            light: lighting(&data.present.render),
            rng: 42,
            trauma: 0.0,
            dir: Vec2::Y,
            frame: 0,
            parts: Vec::new(),
            next: 0,
            sweeps: Default::default(),
            rings: Vec::new(),
            ring_next: 0,
            core_flashes: Vec::new(),
            core_next: 0,
            scorches: Vec::new(),
            scorch_next: 0,
            preview: ShotPreview::default(),
            flashes: Vec::new(),
            flash_next: 0,
            impact_flash_rgb: Vec3::ZERO,
            impact_bloom: 0.0,
            impact_exposure: 0.0,
            chain_blasts: 0,
            chain_timer: 0.0,
            hitstop_cooldown: 0.0,
            slomo_cooldown: 0.0,
            floaters: Vec::new(),
            damage: default(),
            turn: TurnStats::default(),
            spell_of: [0; 64],
            trail: Vec::new(),
            last: Vec::new(),
            floor_watch: Vec::new(),
            retreat: None,
            blocks: [false; 256],
            tones: Vec::new(),
            seat_colors: Vec::new(),
            colorblind_mode: 0,
            ramp: Vec::new(),
            body_font: Handle::default(),
            head_font: Handle::default(),
            hud_callouts: false,
            font_ppc: 0.0,
            you_chevron: Handle::default(),
            you_markers: Vec::new(),
            taken: Vec::new(),
            last_match_gen: 0,
            slingshot_ring_img: Handle::default(),
            slingshot_ring: None,
            slingshot_cancel: None,
            aim_readout: None,
        };
        for i in 0..100 {
            j.burst_sized(
                Vec2::new(i as f32, 0.0),
                40,
                (10.0, 50.0),
                0.5,
                (0.5, 1.0),
                &[Color::WHITE],
                true,
                100.0,
                (2.0, 1.0),
                1.5,
                0.0,
            );
            j.push_scorch(ScorchDecal {
                cell: Vec2::new(i as f32 * 40.0, 0.0),
                size: 24.0,
                age: 0.0,
                max: 30.0,
                rot: 0.0,
            });
            j.push_core_flash(CoreFlash {
                cell: Vec2::ZERO,
                size_from: 10.0,
                size_to: 20.0,
                age: 0.0,
                max: 0.1,
                color_hot: Color::WHITE,
                color_cool: Color::BLACK,
                rot: 0.0,
            });
            j.push_ring(Ring {
                cell: Vec2::ZERO,
                from: 1.0,
                to: 10.0,
                age: 0.0,
                max: 0.2,
                color: Color::WHITE,
                alpha_from: 1.0,
                alpha_to: 0.0,
                thickness: 1.0,
                ease_out: true,
                follow: None,
            });
            j.flash_secs(Vec2::ZERO, Vec3::ONE, 2.0, 32.0, 0.2, false);
        }
        assert!(j.parts.len() <= MAX_PARTICLE_CAP);
        assert_eq!(j.scorches.len(), MAX_SCORCHES);
        assert_eq!(j.core_flashes.len(), MAX_CORE_FLASHES);
        assert_eq!(j.rings.len(), MAX_RINGS);
        assert_eq!(j.flashes.len(), MAX_FLASHES);
    }

    #[test]
    fn damage_pop_punches_above_base_scale_and_settles() {
        let peak = damage_pop_scale(1.0, 1.4);
        let settled = damage_pop_scale(0.0, 1.4);
        assert!(peak > 1.4 * 1.5, "expected elastic overshoot, got {peak}");
        assert!((settled - 1.4).abs() < 1e-4);
        assert!(damage_rise_curve(0.35) >= 0.99);
        assert!(damage_rise_curve(0.72) > damage_rise_curve(0.35));
    }

    #[test]
    #[ignore = "perf benchmark for recorded Caldera explosions in juice::events and juice::simulate"]
    fn bench_monolith_juice() {
        use std::collections::BTreeMap;
        use std::time::{Duration, Instant};

        fn load_events(path: &str) -> (u32, u32, BTreeMap<u32, Vec<SimEvent>>) {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                panic!("missing {path} (run harness monolith_bench first): {e}")
            });
            let mut by_tick: BTreeMap<u32, Vec<SimEvent>> = BTreeMap::new();
            let mut min_t = u32::MAX;
            let mut max_t = 0u32;
            for line in text.lines().skip(1) {
                if line.trim().is_empty() {
                    continue;
                }
                let mut it = line.split(',');
                let t: u32 = it.next().unwrap().parse().unwrap();
                let x: i32 = it.next().unwrap().parse().unwrap();
                let y: i32 = it.next().unwrap().parse().unwrap();
                let radius: u16 = it.next().unwrap().parse().unwrap();
                min_t = min_t.min(t);
                max_t = max_t.max(t);
                by_tick.entry(t).or_default().push(SimEvent::Explosion {
                    at: sim::Px { x, y },
                    radius,
                });
            }
            (min_t, max_t, by_tick)
        }

        fn pct(sorted: &[u64], num: usize, den: usize) -> u64 {
            if sorted.is_empty() {
                return 0;
            }
            sorted[((sorted.len() - 1) * num) / den]
        }

        fn run_case(label: &str, path: &str, hitstop: bool, tail_frames: u32) {
            let (min_t, max_t, by_tick) = load_events(path);
            let total_explosions: usize = by_tick.values().map(Vec::len).sum();
            if total_explosions == 0 {
                println!("{label} has no explosions to drive shake or hitstop");
                return;
            }
            let data = GameData::load().expect("load GameData");
            let mut cfg = Config::defaults();
            cfg.fx.juice = true;
            cfg.fx.light = true;
            cfg.fx.hitstop = hitstop;
            cfg.fx.shake = 1.0;
            cfg.fx.reduced_flash = false;

            let mut level = sim::Level::flat(512, 288);
            // Fill the lower arena with stone so the debris check loop hits solid terrain.
            let stone_id = data
                .tables
                .materials
                .iter()
                .enumerate()
                .find(|(_, m)| m.name.eq_ignore_ascii_case("Stone"))
                .map(|(i, _)| sim::MatId(i as u8))
                .unwrap_or(sim::MatId(1));
            for y in 120..288u16 {
                for x in 0..512u16 {
                    level.cells[usize::from(y) * 512 + usize::from(x)] = stone_id;
                }
            }
            let init = sim::MatchInit {
                seed: 1,
                level,
                seats: vec![sim::SeatInit {
                    team: sim::TeamId(0),
                    artificers: 1,
                    spellbook: data.tables.default_spellbook.clone(),
                    tombstone: sim::TombstoneMask::SOLID,
                }],
                config: sim::MatchConfig {
                    mode: sim::MatchMode::Sandbox,
                    ..sim::MatchConfig::duel()
                },
            };
            let sim_inst = sim::Sim::new(data.tables.clone(), &init).expect("Sim::new");

            let default_book = data.tables.default_spellbook.clone();
            let mut app = fx_app(data, cfg, Vec2::new(1280., 720.));
            app.insert_resource(WorldSource::Sim {
                sim: Box::new(sim_inst),
                spawns: vec![(160, 232)],
                books: vec![default_book],
            });

            let mut ev_sched = Schedule::default();
            ev_sched.add_systems(events);
            let mut sim_sched = Schedule::default();
            sim_sched.add_systems(simulate);

            let mut ev_us: Vec<u64> = Vec::new();
            let mut sim_us: Vec<u64> = Vec::new();
            let mut peak_rings = 0usize;
            let mut peak_flashes = 0usize;
            let mut peak_parts = 0usize;
            let mut peak_core = 0usize;
            let mut peak_scorch = 0usize;
            let mut peak_lights = 0usize;
            let mut frozen_frames = 0u32;
            let mut slomo_frames = 0u32;
            let mut min_scale = 1.0f32;
            let mut max_total_us = 0u64;
            let mut max_total_frame = 0u32;
            let mut peak_rings_frame = 0u32;
            let mut peak_flashes_frame = 0u32;

            let dt = Duration::from_secs_f64(1.0 / 60.0);
            let start_tick = min_t.saturating_sub(1);
            let end_tick = max_t.saturating_add(tail_frames);
            for t in start_tick..=end_tick {
                {
                    let mut time = app.world_mut().resource_mut::<Time<Real>>();
                    time.advance_by(dt);
                }
                {
                    let mut clock = app.world_mut().resource_mut::<SimClock>();
                    clock.hold = (clock.hold - (1.0 / 60.0)).max(0.0);
                    clock.frame_events.clear();
                    if let Some(ev) = by_tick.get(&t) {
                        clock.frame_events.extend_from_slice(ev);
                    }
                    clock.ticks_last_frame = 1;
                }
                app.world_mut().resource_mut::<Lights>().0.clear();

                let t0 = Instant::now();
                ev_sched.run(app.world_mut());
                let e_us = t0.elapsed().as_nanos() as u64 / 1000;

                let t1 = Instant::now();
                sim_sched.run(app.world_mut());
                let s_us = t1.elapsed().as_nanos() as u64 / 1000;

                ev_us.push(e_us);
                sim_us.push(s_us);
                let tot = e_us + s_us;
                if tot > max_total_us {
                    max_total_us = tot;
                    max_total_frame = t;
                }
                let j = app.world().resource::<Juice>();
                if j.rings.len() > peak_rings {
                    peak_rings = j.rings.len();
                    peak_rings_frame = t;
                }
                if j.flashes.len() > peak_flashes {
                    peak_flashes = j.flashes.len();
                    peak_flashes_frame = t;
                }
                peak_parts = peak_parts.max(j.parts.len());
                peak_core = peak_core.max(j.core_flashes.len());
                peak_scorch = peak_scorch.max(j.scorches.len());
                peak_lights = peak_lights.max(app.world().resource::<Lights>().0.len());
                if app.world().resource::<SimClock>().hold > 0.0 {
                    frozen_frames += 1;
                }
                let sc = app.world().resource::<PresentationTimeScale>().scale;
                if sc < 0.99 {
                    slomo_frames += 1;
                }
                min_scale = min_scale.min(sc);
            }
            let total_frames = ev_us.len() as u32;
            let mut ev_s = ev_us.clone();
            let mut sim_s = sim_us.clone();
            let mut tot_s: Vec<u64> = ev_us.iter().zip(&sim_us).map(|(a, b)| a + b).collect();
            ev_s.sort_unstable();
            sim_s.sort_unstable();
            tot_s.sort_unstable();
            let tot_ms: f64 = tot_s.iter().sum::<u64>() as f64 / 1000.0;
            println!(
                "\n=== Juice Bench: {label} (hitstop={hitstop}, explosions={total_explosions}, frames={total_frames}) ==="
            );
            println!(
                "  events_us:   p50={:5} p95={:5} p99={:5} max={:6} sum_ms={:.2}",
                pct(&ev_s, 50, 100),
                pct(&ev_s, 95, 100),
                pct(&ev_s, 99, 100),
                ev_s.last().copied().unwrap_or(0),
                ev_s.iter().sum::<u64>() as f64 / 1000.0
            );
            println!(
                "  simulate_us: p50={:5} p95={:5} p99={:5} max={:6} sum_ms={:.2}",
                pct(&sim_s, 50, 100),
                pct(&sim_s, 95, 100),
                pct(&sim_s, 99, 100),
                sim_s.last().copied().unwrap_or(0),
                sim_s.iter().sum::<u64>() as f64 / 1000.0
            );
            println!(
                "  combined_us: p50={:5} p95={:5} p99={:5} max={:6} (at t={max_total_frame}) sum_ms={tot_ms:.2}",
                pct(&tot_s, 50, 100),
                pct(&tot_s, 95, 100),
                pct(&tot_s, 99, 100),
                tot_s.last().copied().unwrap_or(0),
            );
            println!(
                "  peaks: rings={peak_rings} (t={peak_rings_frame}) flashes={peak_flashes} (t={peak_flashes_frame}) lights_pushed={peak_lights} parts={peak_parts} core={peak_core} scorch={peak_scorch}"
            );
            println!(
                "  feel: frozen_frames={frozen_frames}/{total_frames} ({:.1}%) slomo_frames={slomo_frames}/{total_frames} ({:.1}%) min_time_scale={min_scale:.2}",
                frozen_frames as f64 * 100.0 / total_frames as f64,
                slomo_frames as f64 * 100.0 / total_frames as f64,
            );
            let j = app.world().resource::<Juice>();
            println!(
                "  after_{tail_frames}_tail_frames: rings={} flashes={} parts={}",
                j.rings.len(),
                j.flashes.len(),
                j.parts.len()
            );
        }

        let dir = std::env::var("MONOLITH_CSV_DIR").unwrap_or_else(|_| "/tmp".into());
        for (label, file) in [
            ("drowned_apothecary", "monolith_events_drowned.csv"),
            ("powder_mill", "monolith_events_powder_mill.csv"),
            ("flat_512x288", "monolith_events_flat.csv"),
        ] {
            let path = format!("{dir}/{file}");
            run_case(label, &path, true, 60);
            run_case(label, &path, false, 60);
        }
    }
}
