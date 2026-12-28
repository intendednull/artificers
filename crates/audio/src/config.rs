//! The director section of `audio.ron` (tech §11.2): which patch plays for what, on which bus,
//! with which voice cap, priority and rate limit. The synth layers of each patch (oscillators,
//! noise, filters, envelopes) are the backend's business and live beside this section (G2).
//!
//! Authoring uses decibels and names; [`DirectorConfig::compile`] validates the references and
//! converts to the integer form the director runs on, so its output is exactly reproducible.

use serde::{Deserialize, Serialize};
use sim::{DamageKind, StampKind, TickStats, TurnPhase};

use crate::Bus;

/// The director section of `audio.ron`, as authored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DirectorConfig {
    /// One-shot voice budget across all patches (UA §2.1). Loops and music are not counted.
    #[serde(default = "default_max_voices")]
    pub max_voices: u16,
    /// Hard global ceiling on `Bus::Sfx` one-shot starts per 60-frame second (`0` = unlimited).
    /// High-priority cues (`priority >= 80`: UI, KO bells, retreat ticks) bypass this ceiling.
    #[serde(default)]
    pub max_starts_per_sec: u16,
    /// When `true`, new `Bus::Sfx` one-shots (`priority < 80`) attenuate by `1 / sqrt(active_sfx)`
    /// so stacked blasts and reactions stay readable instead of piling up.
    #[serde(default)]
    pub sfx_crowd_duck: bool,
    /// Maximum cumulative linear gain (per mille) across all live `Bus::Sfx` voices (`0` = none).
    /// When live SFX gain exceeds this ceiling, `Bus::Sfx` smoothly ducks to stay under it.
    #[serde(default)]
    pub sfx_gain_ceiling: u16,
    pub patches: Vec<Patch>,
    /// Sim event → patches. Several rows for one key layer their patches.
    #[serde(default)]
    pub events: Vec<EventRule>,
    /// `TickStats` class → continuous loop or rate-limited one-shot.
    #[serde(default)]
    pub classes: Vec<ClassRule>,
    /// Sustained-interaction aggregators: repeated reactions crossfade into a single warm loop.
    #[serde(default)]
    pub sustained: Vec<SustainedRule>,
    /// `TickStats::hover` (hovering artificers) → usually a `Loop` (UA §2.3 hover boots).
    #[serde(default)]
    pub hover: Option<ClassPlay>,
    #[serde(default)]
    pub retreat: Option<Retreat>,
    #[serde(default)]
    pub ambience: Option<Ambience>,
    /// Distance attenuation of positioned sounds (UA §2.1).
    #[serde(default)]
    pub space: Space,
    /// The generative score (UA §2.4): which loops and stings each music state plays.
    #[serde(default)]
    pub music: Option<Music>,
}

/// Sustained-interaction aggregator: when a reaction category repeats rapidly or runs for a
/// prolonged stretch, the director suppresses harsh one-shot retriggering (and crossfades out
/// any base class loop) in favour of one warm, gain-capped looping bed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SustainedRule {
    /// Category name (e.g. `"sustained_fire"`, `"sustained_sizzle"`).
    pub name: String,
    /// Looping patch played while sustained.
    pub patch: String,
    /// Patch names whose repeated triggers feed this category and are suppressed while engaged.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Sim events that feed this category directly (even if not bound to a one-shot patch).
    #[serde(default)]
    pub events: Vec<EventKey>,
    /// Sfx class names whose continuous tick activity feeds this category.
    #[serde(default)]
    pub classes: Vec<String>,
    /// Rolling window in 60 Hz frames for trigger-rate detection (`30` = 0.5 s).
    #[serde(default = "default_sustained_window")]
    pub window_frames: u16,
    /// Distinct active trigger frames within `window_frames` required to engage.
    #[serde(default = "default_sustained_threshold")]
    pub threshold: u16,
    /// Consecutive active ticks of a bound class required to engage (`0` = disabled).
    #[serde(default = "default_sustained_class_frames")]
    pub class_sustain_frames: u16,
    /// Weighted activity level at which the bed reaches `max_gain_db`.
    #[serde(default = "default_sustained_full")]
    pub full_activity: u32,
    /// Maximum gain cap for the sustained bed in dB (clamped `<= 0.0 dB`).
    #[serde(default = "default_sustained_max_gain_db")]
    pub max_gain_db: f32,
    /// Gain fade-in step per frame, per mille.
    #[serde(default = "default_sustained_attack")]
    pub attack: u16,
    /// Gain fade-out step per frame, per mille.
    #[serde(default = "default_sustained_release")]
    pub release: u16,
    /// Idle grace frames after last activity before ramping down.
    #[serde(default = "default_sustained_hold")]
    pub hold_frames: u16,
}

fn default_sustained_window() -> u16 {
    30
}
fn default_sustained_threshold() -> u16 {
    4
}
fn default_sustained_class_frames() -> u16 {
    30
}
fn default_sustained_full() -> u32 {
    24
}
fn default_sustained_max_gain_db() -> f32 {
    -4.0
}
fn default_sustained_attack() -> u16 {
    40
}
fn default_sustained_release() -> u16 {
    25
}
fn default_sustained_hold() -> u16 {
    10
}

/// Music state → patches (UA §2.4). Loops are held while their state lasts and cross-fade
/// (Stop + Play) on change; stings are one-shots on entering the state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Music {
    #[serde(default)]
    pub menu: Vec<String>,
    #[serde(default)]
    pub crafting: Vec<String>,
    #[serde(rename = "match", default)]
    pub in_match: Vec<String>,
    #[serde(default)]
    pub sudden_death: Vec<String>,
    #[serde(default)]
    pub victory: Option<String>,
    #[serde(default)]
    pub defeat: Option<String>,
    /// Loops that follow the sudden-death transposition (restarted a half step up).
    #[serde(default)]
    pub transposed: Vec<String>,
    /// A one-shot repeated during `Menu` every `every.0..=every.1` frames (Rhodes swell).
    #[serde(default)]
    pub swell: Option<Swell>,
    /// Additional procedural stings/loops suppressed whenever streamed ACE Music is active
    /// (e.g. `sting_turn_intro`, which otherwise plays an intermittent synth drone over music).
    #[serde(default)]
    pub suppress_with_music: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Swell {
    pub patch: String,
    pub every: (u16, u16),
}

/// Distance attenuation and offscreen culling of positioned sounds: 0 dB while the view is at
/// most `zoom_near` cells wide, falling linearly to `zoom_db` at `zoom_far`; on-screen sounds are
/// unattenuated, falling linearly to `offscreen_db` at one viewport width from the centre.
/// When `micro_cull_pct > 0`, micro-reaction patches beyond `micro_cull_pct%` of the viewport
/// dimension from the camera centre are culled completely; when `cull_pct > 0`, all positioned
/// sounds beyond `cull_pct%` are culled.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Space {
    #[serde(default = "default_zoom_near")]
    pub zoom_near: u16,
    #[serde(default = "default_zoom_far")]
    pub zoom_far: u16,
    #[serde(default = "default_zoom_db")]
    pub zoom_db: f32,
    #[serde(default = "default_offscreen_db")]
    pub offscreen_db: f32,
    /// Distance (percent of viewport width/height from centre) beyond which `micro` patches cull.
    /// `0` disables culling.
    #[serde(default)]
    pub micro_cull_pct: u16,
    /// Distance (percent of viewport width/height from centre) beyond which any positioned patch
    /// culls. `0` disables culling.
    #[serde(default)]
    pub cull_pct: u16,
}

impl Default for Space {
    fn default() -> Space {
        Space {
            zoom_near: default_zoom_near(),
            zoom_far: default_zoom_far(),
            zoom_db: default_zoom_db(),
            offscreen_db: default_offscreen_db(),
            micro_cull_pct: 0,
            cull_pct: 0,
        }
    }
}

fn default_zoom_near() -> u16 {
    512
}
fn default_zoom_far() -> u16 {
    1024
}
fn default_zoom_db() -> f32 {
    -4.0
}
fn default_offscreen_db() -> f32 {
    -6.0
}

fn default_max_voices() -> u16 {
    24
}

/// One patch as the director sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    pub name: String,
    #[serde(default = "default_bus")]
    pub bus: Bus,
    /// Concurrent voices of this patch (UA §2.2 "Max N"). The oldest is stolen past it.
    #[serde(default = "default_patch_voices")]
    pub max_voices: u8,
    /// Higher wins when the global budget is full. UI should sit above foley.
    #[serde(default = "default_priority")]
    pub priority: u8,
    #[serde(default)]
    pub gain_db: f32,
    /// Frames (60 Hz) a one-shot occupies its voice. Ignored for loops.
    #[serde(default = "default_len")]
    pub len: u16,
    /// Minimum frames between two starts of this patch; extra triggers are dropped.
    #[serde(default)]
    pub min_gap: u16,
    /// Duck the ambience bus while this patch plays (UA §2.2 gunpowder: `-6 dB`).
    #[serde(default)]
    pub duck: Option<Duck>,
    /// Micro-reaction patch (sizzle, burn, splash, dig, minor impacts): culled cleanly when far
    /// offscreen if `space.micro_cull_pct > 0`.
    #[serde(default)]
    pub micro: bool,
}

fn default_bus() -> Bus {
    Bus::Sfx
}
fn default_patch_voices() -> u8 {
    4
}
fn default_priority() -> u8 {
    50
}
fn default_len() -> u16 {
    30
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Duck {
    pub db: f32,
    pub frames: u16,
}

/// Which sim event a rule listens for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EventKey {
    /// Entering a phase (turn-intro sting, …).
    Phase(TurnPhase),
    TurnBegan,
    WindChanged,
    InputRejected,
    Cast,
    SwiftCast,
    BodySpawned,
    Impact,
    Explosion,
    Damage(DamageKind),
    StainChanged,
    StatusApplied,
    Knockout,
    /// The second and later knockouts within one turn (UA §2.4 multi-kill sting).
    MultiKill,
    RingOut,
    /// A artificer's stride; the material under it rides along as the voice's `variant`.
    Footstep,
    /// A artificer touched down; `variant` is the material.
    Landed,
    SuddenDeath,
    MatchEnded,
    /// A Terrain-Flux stamp began (`Fill`, `Erase`, `Shatter`, `Transmute`); `variant` is `MatId`.
    Stamp(StampKind),
    /// The last support of a suspended structure gave way.
    SupportLost,
    FoundryBell,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventRule {
    pub on: EventKey,
    pub patch: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClassRule {
    /// Audio class name, as named by reaction rows' `sfx`.
    pub class: String,
    pub play: ClassPlay,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClassPlay {
    /// A continuous loop whose gain follows the class count (UA §2.2 fire, acid).
    Loop {
        patch: String,
        /// Count per tick at which the loop reaches full gain.
        full: u32,
        /// Largest gain rise per frame, per mille.
        #[serde(default = "default_attack")]
        attack: u16,
        /// Largest gain fall per frame, per mille.
        #[serde(default = "default_release")]
        release: u16,
    },
    /// A one-shot fired when the class count in a tick reaches `min_count`, subject to the
    /// patch's cap and gap (UA §2.2 quench).
    Burst {
        patch: String,
        #[serde(default = "default_min_count")]
        min_count: u32,
    },
}

fn default_attack() -> u16 {
    1000
}
fn default_release() -> u16 {
    50
}
fn default_min_count() -> u32 {
    1
}

/// Retreat-phase pocket watch (UA §2.3): ticks every `interval`, every `final_interval` in the
/// last `final_window` sim ticks, plus a pulse loop held for the phase.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Retreat {
    pub tick: String,
    #[serde(default)]
    pub pulse: Option<String>,
    #[serde(default = "default_interval")]
    pub interval: u16,
    #[serde(default = "default_final_window")]
    pub final_window: u16,
    #[serde(default = "default_final_interval")]
    pub final_interval: u16,
}

fn default_interval() -> u16 {
    30
}
fn default_final_window() -> u16 {
    60
}
fn default_final_interval() -> u16 {
    15
}

/// The ambient beds (UA §2.4): rain on stone and cellar wind, muffled underground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ambience {
    pub beds: Vec<String>,
    #[serde(default = "default_underground_db")]
    pub underground_db: f32,
}

fn default_underground_db() -> f32 {
    -4.0
}

/// Why a config was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    Parse(String),
    UnknownPatch {
        patch: String,
        used_by: String,
    },
    DuplicatePatch(String),
    UnknownClass(String),
    TooManyPatches,
    /// A zero interval, `full`, `len` or voice cap.
    Invalid(String),
}

impl core::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            ConfigError::Parse(m) => write!(f, "audio.ron: {m}"),
            ConfigError::UnknownPatch { patch, used_by } => {
                write!(f, "audio.ron: unknown patch `{patch}` in {used_by}")
            }
            ConfigError::DuplicatePatch(p) => write!(f, "audio.ron: patch `{p}` defined twice"),
            ConfigError::UnknownClass(c) => write!(f, "audio.ron: unknown sfx class `{c}`"),
            ConfigError::TooManyPatches => write!(f, "audio.ron: more than 65535 patches"),
            ConfigError::Invalid(m) => write!(f, "audio.ron: {m}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// Index into [`Compiled::patches`].
pub(crate) type PatchIx = u16;

/// The integer form the director runs on.
#[derive(Clone, Debug)]
pub(crate) struct Compiled {
    pub max_voices: u16,
    pub max_starts_per_sec: u16,
    pub sfx_crowd_duck: bool,
    pub sfx_gain_ceiling: u16,
    pub patches: Vec<CPatch>,
    /// Sorted by key; several rows per key allowed.
    pub events: Vec<(EventKey, PatchIx)>,
    /// Indexed by `SfxClass`; slot [`HOVER_SLOT`] is `TickStats::hover`.
    pub classes: [Option<CClass>; SLOTS],
    pub sustained: Vec<CSustained>,
    pub retreat: Option<CRetreat>,
    /// Bed patches and the underground muffle gain, per mille.
    pub ambience: Option<(Vec<PatchIx>, u16)>,
    pub space: CSpace,
    pub music: Option<CMusic>,
}

#[derive(Clone, Debug)]
pub(crate) struct CSustained {
    pub patch: PatchIx,
    pub sources: Vec<PatchIx>,
    pub events: Vec<EventKey>,
    /// Class indices into `TickStats::classes` (`0..TickStats::CLASSES`).
    pub classes: Vec<usize>,
    pub window_frames: u16,
    pub threshold: u16,
    pub class_sustain_frames: u16,
    pub full_activity: u32,
    pub max_gain: u16,
    pub attack: u16,
    pub release: u16,
    pub hold_frames: u16,
}

#[derive(Clone, Debug)]
pub(crate) struct CMusic {
    pub menu: Vec<PatchIx>,
    pub crafting: Vec<PatchIx>,
    pub in_match: Vec<PatchIx>,
    pub sudden_death: Vec<PatchIx>,
    pub victory: Option<PatchIx>,
    pub defeat: Option<PatchIx>,
    pub transposed: Vec<PatchIx>,
    /// `(patch, min frames, max frames)`.
    pub swell: Option<(PatchIx, u16, u16)>,
    pub suppress_with_music: Vec<PatchIx>,
}

/// Continuous-activity slots: the sfx classes, then hover.
pub(crate) const SLOTS: usize = TickStats::CLASSES + 1;
pub(crate) const HOVER_SLOT: usize = TickStats::CLASSES;

#[derive(Clone, Copy, Debug)]
pub(crate) struct CSpace {
    pub zoom_near: u16,
    pub zoom_far: u16,
    /// Per mille at `zoom_far` and beyond.
    pub zoom_gain: u16,
    /// Per mille at one viewport width and beyond.
    pub offscreen_gain: u16,
    /// Percent of viewport dimension from centre at which micro patches cull (`0` = disabled).
    pub micro_cull_pct: u16,
    /// Percent of viewport dimension from centre at which all positioned patches cull (`0` = disabled).
    pub cull_pct: u16,
}

impl Compiled {
    pub fn patch(&self, name: &str) -> Option<PatchIx> {
        self.patches
            .iter()
            .position(|p| p.name == name)
            .map(|i| i as PatchIx) // bounded by the TooManyPatches check
    }
}

#[derive(Clone, Debug)]
pub(crate) struct CPatch {
    pub name: String,
    pub bus: Bus,
    pub max_voices: u8,
    pub priority: u8,
    pub gain: u16,
    pub len: u16,
    pub min_gap: u16,
    /// `(ambience gain per mille, frames)`.
    pub duck: Option<(u16, u16)>,
    pub micro: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum CClass {
    Loop {
        patch: PatchIx,
        full: u32,
        attack: u16,
        release: u16,
    },
    Burst {
        patch: PatchIx,
        min_count: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CRetreat {
    pub tick: PatchIx,
    pub pulse: Option<PatchIx>,
    pub interval: u16,
    pub final_window: u16,
    pub final_interval: u16,
}

fn ron_options() -> ron::Options {
    ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
}

/// Decibels to a linear gain in per mille, clamped to `0..=4000`.
pub fn db_to_milli(db: f32) -> u16 {
    if !db.is_finite() {
        return if db > 0.0 { 4000 } else { 0 };
    }
    let g = 10f64.powf(f64::from(db) / 20.0) * 1000.0;
    g.round().clamp(0.0, 4000.0) as u16
}

impl DirectorConfig {
    /// Parses a bare director section, `( max_voices: …, patches: [ … ], … )`.
    pub fn from_ron(text: &str) -> Result<DirectorConfig, ConfigError> {
        ron_options()
            .from_str(text)
            .map_err(|e| ConfigError::Parse(e.to_string()))
    }

    /// Reads the `director` field of a whole `audio.ron` file,
    /// `Audio(director: ( … ), patches: [ … ])`. Other fields (the synth layers, read by the
    /// client) are ignored.
    pub fn from_audio_ron(text: &str) -> Result<DirectorConfig, ConfigError> {
        #[derive(Deserialize)]
        #[serde(rename = "Audio")]
        struct AudioFile {
            director: DirectorConfig,
        }
        ron_options()
            .from_str::<AudioFile>(text)
            .map(|f| f.director)
            .map_err(|e| ConfigError::Parse(e.to_string()))
    }

    /// Validates names and converts to integers. `class_names[i]` names `SfxClass` `i` (from
    /// content's compiled tables).
    pub(crate) fn compile<S: AsRef<str>>(
        &self,
        class_names: &[S],
    ) -> Result<Compiled, ConfigError> {
        let mut patches: Vec<CPatch> = Vec::with_capacity(self.patches.len());
        if self.patches.len() > usize::from(u16::MAX) {
            return Err(ConfigError::TooManyPatches);
        }
        for p in &self.patches {
            if patches.iter().any(|q| q.name == p.name) {
                return Err(ConfigError::DuplicatePatch(p.name.clone()));
            }
            if p.max_voices == 0 || p.len == 0 {
                return Err(ConfigError::Invalid(format!(
                    "patch `{}`: max_voices and len must be > 0",
                    p.name
                )));
            }
            patches.push(CPatch {
                name: p.name.clone(),
                bus: p.bus,
                max_voices: p.max_voices,
                priority: p.priority,
                gain: db_to_milli(p.gain_db),
                len: p.len,
                min_gap: p.min_gap,
                duck: p.duck.map(|d| (db_to_milli(d.db).min(1000), d.frames)),
                micro: p.micro,
            });
        }
        let find = |name: &str, used_by: &str| -> Result<PatchIx, ConfigError> {
            patches
                .iter()
                .position(|p| p.name == name)
                .map(|i| i as PatchIx) // bounded by the TooManyPatches check
                .ok_or_else(|| ConfigError::UnknownPatch {
                    patch: name.to_owned(),
                    used_by: used_by.to_owned(),
                })
        };

        let mut events = Vec::with_capacity(self.events.len());
        for r in &self.events {
            events.push((r.on, find(&r.patch, &format!("events {:?}", r.on))?));
        }
        events.sort_by_key(|&(k, _)| k); // stable: rows of one key keep their order

        let mut classes = [None; SLOTS];
        let mut rules: Vec<(usize, &ClassPlay, String)> = Vec::new();
        for r in &self.classes {
            let ix = class_names
                .iter()
                .take(TickStats::CLASSES)
                .position(|n| n.as_ref() == r.class)
                .ok_or_else(|| ConfigError::UnknownClass(r.class.clone()))?;
            rules.push((ix, &r.play, format!("classes `{}`", r.class)));
        }
        if let Some(h) = &self.hover {
            rules.push((HOVER_SLOT, h, "hover".into()));
        }
        for (ix, play, used_by) in rules {
            classes[ix] = Some(match play {
                ClassPlay::Loop {
                    patch,
                    full,
                    attack,
                    release,
                } => {
                    if *full == 0 || *attack == 0 || *release == 0 {
                        return Err(ConfigError::Invalid(format!(
                            "{used_by}: full, attack and release must be > 0"
                        )));
                    }
                    CClass::Loop {
                        patch: find(patch, &used_by)?,
                        full: *full,
                        attack: *attack,
                        release: *release,
                    }
                }
                ClassPlay::Burst { patch, min_count } => CClass::Burst {
                    patch: find(patch, &used_by)?,
                    min_count: (*min_count).max(1),
                },
            });
        }

        let mut sustained = Vec::with_capacity(self.sustained.len());
        for s in &self.sustained {
            let used_by = format!("sustained `{}`", s.name);
            if s.window_frames == 0
                || s.threshold == 0
                || s.full_activity == 0
                || s.attack == 0
                || s.release == 0
            {
                return Err(ConfigError::Invalid(format!(
                    "{used_by}: window_frames, threshold, full_activity, attack and release must be > 0"
                )));
            }
            let patch = find(&s.patch, &used_by)?;
            let sources = s
                .sources
                .iter()
                .map(|src| find(src, &used_by))
                .collect::<Result<Vec<_>, _>>()?;
            let s_classes = s
                .classes
                .iter()
                .map(|c| {
                    class_names
                        .iter()
                        .take(TickStats::CLASSES)
                        .position(|n| n.as_ref() == c)
                        .ok_or_else(|| ConfigError::UnknownClass(c.clone()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            sustained.push(CSustained {
                patch,
                sources,
                events: s.events.clone(),
                classes: s_classes,
                window_frames: s.window_frames,
                threshold: s.threshold,
                class_sustain_frames: s.class_sustain_frames,
                full_activity: s.full_activity,
                max_gain: db_to_milli(s.max_gain_db).clamp(1, 1000),
                attack: s.attack,
                release: s.release,
                hold_frames: s.hold_frames,
            });
        }

        let retreat = match &self.retreat {
            None => None,
            Some(r) => {
                if r.interval == 0 || r.final_interval == 0 {
                    return Err(ConfigError::Invalid(
                        "retreat: intervals must be > 0".into(),
                    ));
                }
                Some(CRetreat {
                    tick: find(&r.tick, "retreat.tick")?,
                    pulse: r
                        .pulse
                        .as_deref()
                        .map(|p| find(p, "retreat.pulse"))
                        .transpose()?,
                    interval: r.interval,
                    final_window: r.final_window,
                    final_interval: r.final_interval,
                })
            }
        };
        let ambience = match &self.ambience {
            None => None,
            Some(a) => Some((
                a.beds
                    .iter()
                    .map(|b| find(b, "ambience.beds"))
                    .collect::<Result<Vec<_>, _>>()?,
                db_to_milli(a.underground_db).min(1000),
            )),
        };
        let sp = self.space;
        if sp.zoom_far <= sp.zoom_near {
            return Err(ConfigError::Invalid(
                "space: zoom_far must exceed zoom_near".into(),
            ));
        }
        let space = CSpace {
            zoom_near: sp.zoom_near,
            zoom_far: sp.zoom_far,
            zoom_gain: db_to_milli(sp.zoom_db).min(1000),
            // "never muted": at least -60 dB
            offscreen_gain: db_to_milli(sp.offscreen_db).clamp(1, 1000),
            micro_cull_pct: sp.micro_cull_pct,
            cull_pct: sp.cull_pct,
        };
        let music = match &self.music {
            None => None,
            Some(m) => {
                let list = |v: &[String], what: &str| -> Result<Vec<PatchIx>, ConfigError> {
                    v.iter().map(|n| find(n, what)).collect()
                };
                let one =
                    |v: &Option<String>, what: &str| -> Result<Option<PatchIx>, ConfigError> {
                        v.as_deref().map(|n| find(n, what)).transpose()
                    };
                let swell = match &m.swell {
                    None => None,
                    Some(sw) => {
                        if sw.every.0 == 0 || sw.every.1 < sw.every.0 {
                            return Err(ConfigError::Invalid(
                                "music.swell: every must be (min > 0, max >= min)".into(),
                            ));
                        }
                        Some((find(&sw.patch, "music.swell")?, sw.every.0, sw.every.1))
                    }
                };
                Some(CMusic {
                    menu: list(&m.menu, "music.menu")?,
                    crafting: list(&m.crafting, "music.crafting")?,
                    in_match: list(&m.in_match, "music.match")?,
                    sudden_death: list(&m.sudden_death, "music.sudden_death")?,
                    victory: one(&m.victory, "music.victory")?,
                    defeat: one(&m.defeat, "music.defeat")?,
                    transposed: list(&m.transposed, "music.transposed")?,
                    swell,
                    suppress_with_music: list(&m.suppress_with_music, "music.suppress_with_music")?,
                })
            }
        };
        Ok(Compiled {
            music,
            max_voices: self.max_voices,
            max_starts_per_sec: self.max_starts_per_sec,
            sfx_crowd_duck: self.sfx_crowd_duck,
            sfx_gain_ceiling: self.sfx_gain_ceiling,
            patches,
            events,
            classes,
            sustained,
            retreat,
            ambience,
            space,
        })
    }
}
