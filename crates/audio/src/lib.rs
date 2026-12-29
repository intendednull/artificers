//! Bevy-free audio director (tech §11.2, UA Part II): turns [`sim::SimEvent`]s,
//! [`sim::TickStats`], UI cues and the camera view into backend-agnostic [`AudioCommand`]s,
//! enforcing voice caps, stealing, rate limits, ducking and buses.
//!
//! ```text
//! SimEvent (discrete) ─┐
//! TickStats (continuous)├─► AudioDirector ──► AudioCommand ──► AudioBackend
//! UiEffect::Sfx ───────┘                                      ├─ WebAudio (client, G2)
//!                                                             └─ NullBackend (tests, headless)
//! ```
//!
//! # Driving it
//!
//! The shell calls, per 60 Hz client frame and in this order:
//!
//! 1. [`AudioDirector::sim_tick`] once per sim tick applied this frame (zero or more),
//! 2. [`AudioDirector::cue`] for each UI or match-lifecycle cue,
//! 3. [`AudioDirector::frame`] once, with the camera [`View`],
//!
//! then hands [`AudioDirector::drain`] a backend. Settings go through
//! [`AudioDirector::set_settings`] whenever they change.
//!
//! # Determinism
//!
//! The director is a pure function of its call sequence: integer state, ordered containers, no
//! clock, no randomness. Equal call sequences give equal command logs on every target, which is
//! what makes "this action triggered that sound" assertable. It only borrows sim outputs
//! immutably and holds no handle on the sim, so it cannot feed back into it (tech §11.2).
//!
//! # Voice model
//!
//! One-shots occupy a voice for their patch's `len` frames. A patch at its own cap steals its
//! oldest voice; at the global budget ([`DirectorConfig::max_voices`]) the lowest-priority,
//! oldest voice with priority ≤ the newcomer's is stolen. A voice started in the current frame is
//! never stolen, so a burst of N triggers in one tick costs at most `cap` starts, not N stop/start
//! pairs. `min_gap` drops re-triggers of a patch within that many frames. Loops (continuous
//! classes, the retreat pulse, the ambient bed) are held outside the one-shot budget.

pub mod clip_player;
mod composer;
mod config;
mod element_sounds;
pub mod synth;

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};
use sim::{Outcome, SimEvent, TeamId, TickStats, TurnPhase};

use composer::Composer;
pub use config::{
    Ambience, ClassPlay, ClassRule, ConfigError, DirectorConfig, Duck, EventKey, EventRule, Music,
    Patch, Retreat, Space, SustainedRule, Swell, db_to_milli,
};
use config::{CClass, CPatch, Compiled, PatchIx, SLOTS};
use element_sounds::{ClipRole, ProfileIx, Selection};
pub use element_sounds::{ElementSounds, Gesture};

/// The name of a composed voice in [`AudioDirector::voices_of`].
pub const COMPOSED_PATCH: &str = "composed_reaction";

/// Five independent mix buses (UA §2.1 + P0A bus split). `Master` scales the other four.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Bus {
    Master,
    /// Streamed soundtrack (ACE Music) and procedural score fallback.
    Music,
    /// Environmental ambience beds, sustained environmental beds, and atmospheric stings.
    Ambience,
    /// Combat, spells, reaction foley, explosions, and sustained rumble.
    Sfx,
    /// UI clicks, hovers, page turns, and errors.
    Ui,
}

/// A voice handle, unique for the director's lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VoiceId(pub u32);

/// Generative score states (UA §2.4). The backend owns the music itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MusicState {
    Silent,
    /// Lab and settings. The procedural fallback uses the Dorian drone and Rhodes swells.
    Menu,
    /// Editors (spellcraft, world canvas, pixel wardrobe).
    Crafting,
    /// The subdued bass pulse of an active match.
    Match,
    /// Match plus the climbing contrabass ostinato.
    SuddenDeath,
    Victory,
    Defeat,
    /// Pre-match room setup and waiting for players.
    Lobby,
}

/// One clip in a composed voice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipStart {
    /// The clip name in `element-sounds.ron` and in `web/sfx/manifest.json`.
    pub clip: String,
    /// Time after the command.
    pub delay_ms: u16,
    /// Playback rate in per mille. 1000 is the original speed.
    pub rate: u16,
    /// Linear gain in per mille, before the gain of the voice.
    pub gain: u16,
    /// Play only the first part of the clip. `None`: the complete clip.
    pub length_ms: Option<u16>,
    /// The fade at the end of `length_ms`.
    pub fade_out_ms: u16,
}

/// Which layers of a layered battle track sound.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum MusicIntensity {
    /// Another player's turn, or a spectator in turn-based play.
    #[default]
    Calm,
    /// The local player's turn, or a Live Trial.
    Active,
    /// Low health or sudden death.
    Critical,
}

/// What the backend must do. Gains and levels are linear per mille; pan is per mille,
/// `-850..=850` (UA §2.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioCommand {
    Play {
        voice: VoiceId,
        patch: String,
        bus: Bus,
        gain: u16,
        pan: i16,
        /// Held until [`AudioCommand::Stop`]; otherwise the patch's envelope ends it.
        looping: bool,
        /// Patch variant: the `MatId` under a footstep or landing, so the backend can retune
        /// the patch per material.
        variant: Option<u8>,
        /// Transposition in semitones (the sudden-death ostinato's climb).
        semitones: u8,
    },
    /// Starts a voice that plays clips. `Param` and `Stop` apply to it.
    PlayClips {
        voice: VoiceId,
        bus: Bus,
        gain: u16,
        pan: i16,
        /// Held until [`AudioCommand::Stop`].
        looping: bool,
        clips: Vec<ClipStart>,
    },
    /// Adds clips to a voice of [`AudioCommand::PlayClips`], and sets its gain and its pan. If the
    /// clips of the voice ended, the backend starts the voice again.
    AddClips {
        voice: VoiceId,
        bus: Bus,
        gain: u16,
        pan: i16,
        clips: Vec<ClipStart>,
    },
    /// Change a playing loop.
    Param {
        voice: VoiceId,
        gain: u16,
        pan: i16,
    },
    /// Stop with a short fade (stealing, loop end, phase end).
    Stop {
        voice: VoiceId,
    },
    BusLevel {
        bus: Bus,
        level: u16,
    },
    /// The score's state, for telemetry and QA. The director itself plays the state's loops
    /// and stings as ordinary voices; a backend needs no music logic.
    Music {
        state: MusicState,
        transpose: u8,
    },
    /// The map of the match that starts, sent before its [`AudioCommand::Music`]. A backend with
    /// recorded tracks selects the battle music from it.
    MusicMap {
        map: Option<String>,
    },
    /// The layers of the battle track to play. Only a backend with layered tracks uses it.
    MusicIntensity {
        intensity: MusicIntensity,
    },
}

/// Anything that executes [`AudioCommand`]s.
pub trait AudioBackend {
    fn apply(&mut self, cmd: &AudioCommand);
}

/// Records every command. The backend for native, headless and tests (tech §11.2).
#[derive(Clone, Debug, Default)]
pub struct NullBackend {
    pub log: Vec<AudioCommand>,
}

impl AudioBackend for NullBackend {
    fn apply(&mut self, cmd: &AudioCommand) {
        self.log.push(cmd.clone());
    }
}

impl NullBackend {
    /// Patch names of every `Play` in the log, in order.
    pub fn played(&self) -> Vec<&str> {
        self.log
            .iter()
            .filter_map(|c| match c {
                AudioCommand::Play { patch, .. } => Some(patch.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Number of `Play`s of `patch` in the log.
    pub fn count(&self, patch: &str) -> usize {
        self.played().iter().filter(|p| **p == patch).count()
    }

    /// Loops started and not yet stopped, by patch name, in voice order.
    pub fn live_loops(&self) -> Vec<&str> {
        let mut live: BTreeMap<VoiceId, &str> = BTreeMap::new();
        for c in &self.log {
            match c {
                AudioCommand::Play {
                    voice,
                    patch,
                    looping: true,
                    ..
                } => {
                    live.insert(*voice, patch);
                }
                AudioCommand::Stop { voice } => {
                    live.remove(voice);
                }
                _ => {}
            }
        }
        live.into_values().collect()
    }

    /// The last level sent for `bus`, if any.
    pub fn bus_level(&self, bus: Bus) -> Option<u16> {
        self.log.iter().rev().find_map(|c| match c {
            AudioCommand::BusLevel { bus: b, level } if *b == bus => Some(*level),
            _ => None,
        })
    }

    /// The last music state sent, if any.
    pub fn music(&self) -> Option<(MusicState, u8)> {
        self.log.iter().rev().find_map(|c| match c {
            AudioCommand::Music { state, transpose } => Some((*state, *transpose)),
            _ => None,
        })
    }
}

/// The camera, in world pixels (the units of `Px` and `TickStats` x).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    /// Horizontal centre of the viewport.
    pub x: i32,
    /// Vertical centre of the viewport.
    #[serde(default)]
    pub y: i32,
    /// Viewport width; 0 disables panning and horizontal culling.
    pub width: u16,
    /// Viewport height; 0 disables vertical culling.
    #[serde(default)]
    pub height: u16,
    /// Camera deep underground: the ambient bed muffles (UA §2.4).
    pub underground: bool,
}

/// Audio settings (UA §3.9 `tab.settings.audio`). Volumes are percent, `0..=100`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub master: u8,
    #[serde(default = "default_bus_vol")]
    pub music: u8,
    pub sfx: u8,
    pub ambience: u8,
    #[serde(default = "default_bus_vol")]
    pub ui: u8,
    pub muted: bool,
}

fn default_bus_vol() -> u8 {
    100
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            master: 100,
            music: 100,
            sfx: 100,
            ambience: 100,
            ui: 100,
            muted: false,
        }
    }
}

/// UI and match-lifecycle inputs that are not sim events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cue {
    /// A UI sound by patch name (`UiEffect::Sfx`).
    Ui(String),
    /// In the Lab or its settings.
    Menu,
    /// On the room setup or waiting screen, including Quick Duel.
    Lobby,
    /// On an editor screen (spellcraft, world canvas, pixel wardrobe).
    Crafting,
    /// The state of the match changed the wanted battle music layers.
    MusicIntensity(MusicIntensity),
    /// A match began. `local_team` picks victory or defeat music (`None`: hot-seat or
    /// spectator, any win is a victory); `retreat_ticks` is `MatchConfig::retreat`; `map` is the
    /// id of a built-in map, which can have its own battle music (`None`: a player's own map).
    MatchStarted {
        local_team: Option<TeamId>,
        retreat_ticks: u32,
        map: Option<String>,
    },
}

/// Counters for QA and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectorStats {
    pub played: u32,
    pub stolen: u32,
    /// Cap full of voices started this frame, or nothing stealable in the budget.
    pub dropped_cap: u32,
    pub dropped_gap: u32,
    pub dropped_muted: u32,
    /// Dropped by the global per-second SFX start rate ceiling.
    pub dropped_rate: u32,
    /// Dropped because the sound was culled far offscreen.
    pub dropped_culled: u32,
    /// Suppressed because a sustained reaction bed is active for this category.
    pub suppressed_sustained: u32,
    /// UI cues naming no patch.
    pub unknown_cue: u32,
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    patch: PatchIx,
    start: u64,
    end: u64,
    gain: u16,
}

#[derive(Clone, Copy, Debug)]
struct LoopVoice {
    voice: VoiceId,
    gain: u16,
    pan: i16,
    /// Last known column, for attenuation while fading with no centroid.
    x: i32,
}

#[derive(Clone, Copy, Debug, Default)]
struct ClassAcc {
    count: u64,
    x_sum: u64,
    ticks: u32,
}

#[derive(Clone, Copy, Debug)]
struct RetreatClock {
    /// Sim ticks since the phase began.
    elapsed: u32,
    /// `elapsed` at which the next watch tick sounds.
    next: u32,
    pulse: Option<VoiceId>,
}

/// Rolling state for one sustained-interaction category (`sustained_fire`, `sustained_sizzle`,
/// `sustained_rumble`, `sustained_flow`). Pure integer state; bounded queue size.
#[derive(Clone, Debug, Default)]
struct SustainedState {
    /// Distinct trigger frames `(frame, weight)` within the rule's window.
    hits: VecDeque<(u64, u32)>,
    /// Sum of weights in `hits`.
    weight_sum: u32,
    /// Consecutive frames with continuous class activity.
    class_streak: u16,
    /// Last frame `class_streak` was incremented.
    last_class_frame: Option<u64>,
    /// Weighted class activity accumulated during the current frame.
    frame_class_weight: u32,
    /// Last non-zero activity level seen while engaged (held cleanly over short inter-tick gaps).
    held_activity: u32,
    /// Last frame any discrete trigger or class activity arrived.
    last_active: Option<u64>,
    /// Horizontal centroid accumulator for the current frame.
    frame_x_sum: i64,
    frame_x_count: u32,
    /// True once engaged; stays true until faded out to 0 or hard-stopped.
    engaged: bool,
    /// Live sustained loop voice, if playing.
    voice: Option<LoopVoice>,
}

impl SustainedState {
    fn reset(&mut self) {
        self.hits.clear();
        self.weight_sum = 0;
        self.class_streak = 0;
        self.last_class_frame = None;
        self.frame_class_weight = 0;
        self.held_activity = 0;
        self.last_active = None;
        self.frame_x_sum = 0;
        self.frame_x_count = 0;
        self.engaged = false;
        self.voice = None;
    }
}

/// A loop that the composer owns, for example the Lava loop.
#[derive(Clone, Copy, Debug)]
struct ComposedLoop {
    voice: LoopVoice,
    /// The gain and the frame when the last episode ended.
    ended: Option<(u16, u64)>,
}

/// The element sounds: absent until [`AudioDirector::set_element_sounds`].
#[derive(Clone, Debug)]
struct Composition {
    composer: Composer,
    /// `true` when the backend can play all the clips.
    ready: bool,
    /// The director patch that gives a composed voice its limits.
    patch: PatchIx,
    /// Patches that play the loop of a profile.
    loop_patches: Vec<(PatchIx, ProfileIx)>,
    loops: BTreeMap<(ProfileIx, ClipRole), ComposedLoop>,
}

/// Maximum number of composed voices at the same time.
const MAX_COMPOSED: u8 = 4;
/// Frames in which a composed loop fades in, and in which it stops after its last episode.
const COMPOSED_LOOP_ATTACK: u16 = 6;
const COMPOSED_LOOP_TAIL: u64 = 60;

/// Loop param updates smaller than these are not sent (rate limit), unless the target is reached.
const PARAM_GAIN_STEP: u16 = 10;
const PARAM_PAN_STEP: i16 = 20;
/// UA §2.1 pan clamp, per mille.
const PAN_MAX: i64 = 850;
/// Sudden-death transposition cap, semitones.
const SD_MAX_TRANSPOSE: u16 = 12;
/// Bounded rolling window length for sustained trigger tracking.
const MAX_SUSTAINED_HITS: usize = 256;
/// One second in 60 Hz director frames, for `max_starts_per_sec`.
const RATE_WINDOW_FRAMES: u64 = 60;
/// Priority threshold at or above which cues bypass SFX crowd ducking & global rate caps
/// (UI = 100, retreat tick = 90, KO bell / stings = 80).
const HIGH_PRIORITY: u8 = 80;
/// Fast crossfade release step (per mille per frame) when a base class loop yields to its
/// sustained bed (~10 frames = 0.17 s).
const SUSTAINED_CROSSFADE_RELEASE: u16 = 100;

/// The director. See the crate docs for the calling protocol.
#[derive(Clone, Debug)]
pub struct AudioDirector {
    cfg: Compiled,
    now: u64,
    next_voice: u32,
    out: Vec<AudioCommand>,
    stats: DirectorStats,

    voices: BTreeMap<VoiceId, Voice>,
    last_start: BTreeMap<PatchIx, u64>,
    /// Start frames of recent non-high-priority `Bus::Sfx` one-shots, for `max_starts_per_sec`.
    sfx_start_times: VecDeque<u64>,
    loops: [Option<LoopVoice>; SLOTS],
    acc: [ClassAcc; SLOTS],
    /// Rolling state for each configured sustained-interaction category.
    sustained: Vec<SustainedState>,
    /// When `false`, sim events and `TickStats` do not emit SFX (Title backdrop, menus, paused
    /// match/Trial Lab, or post-match modal).
    sim_active: bool,
    /// Latched `true` on `SimEvent::MatchEnded` until the next `Cue::MatchStarted` or
    /// `set_sim_active(true)` resumes a new session.
    match_ended: bool,

    view: View,
    settings: Settings,
    sent_bus: [Option<u16>; 5],
    /// `(ambience gain per mille, until frame)`.
    duck: Option<(u16, u64)>,

    /// Started bed voices and their current gain.
    beds: Vec<(VoiceId, u16)>,
    music: (MusicState, u8),
    /// The intensity the client asked for, and the last one sent.
    intensity: MusicIntensity,
    sent_intensity: Option<MusicIntensity>,
    /// The last map sent.
    map: Option<String>,
    local_team: Option<TeamId>,
    retreat_ticks: u32,
    retreat: Option<RetreatClock>,
    sudden_death_round: Option<u16>,
    kos_this_turn: u16,
    /// Music loops playing: patch, voice, transposition.
    music_loops: Vec<(PatchIx, VoiceId, u8)>,
    /// Frame of the next menu swell, and the swell sequence state.
    swell_at: Option<u64>,
    swell_seq: u32,
    /// When `true`, an external streamed soundtrack (ACE Music) owns the score; the director
    /// still emits `AudioCommand::Music` and combat/UI SFX, while suppressing synthesized
    /// ambience beds (`rain`, `cellar_wind`) and procedural score loops/swells/stings.
    streamed_music: bool,
    composition: Option<Composition>,
}

impl AudioDirector {
    /// Builds a director. `class_names[i]` names `SfxClass` `i` (`Tables::sfx_classes`); the
    /// config refers to classes by name only, so audio edits never touch class order.
    pub fn new<S: AsRef<str>>(
        config: &DirectorConfig,
        class_names: &[S],
    ) -> Result<Self, ConfigError> {
        let cfg = config.compile(class_names)?;
        let sustained_len = cfg.sustained.len();
        Ok(AudioDirector {
            cfg,
            now: 0,
            next_voice: 0,
            out: Vec::new(),
            stats: DirectorStats::default(),
            voices: BTreeMap::new(),
            last_start: BTreeMap::new(),
            sfx_start_times: VecDeque::new(),
            loops: [None; SLOTS],
            acc: [ClassAcc::default(); SLOTS],
            sustained: vec![SustainedState::default(); sustained_len],
            sim_active: true,
            match_ended: false,
            view: View::default(),
            settings: Settings::default(),
            sent_bus: [None; 5],
            duck: None,
            beds: Vec::new(),
            music: (MusicState::Silent, 0),
            intensity: MusicIntensity::Calm,
            sent_intensity: None,
            map: None,
            local_team: None,
            retreat_ticks: 180,
            retreat: None,
            sudden_death_round: None,
            kos_this_turn: 0,
            music_loops: Vec::new(),
            swell_at: None,
            swell_seq: 0,
            streamed_music: false,
            composition: None,
        })
    }

    /// Adds the element sounds. `material_names[i]` names `MatId(i)`. Call this function one time,
    /// after [`AudioDirector::new`]. The synthesized patches play until
    /// [`AudioDirector::set_clips_ready`].
    pub fn set_element_sounds<S: AsRef<str>, M: AsRef<str>>(
        &mut self,
        sounds: &ElementSounds,
        class_names: &[S],
        material_names: &[M],
    ) -> Result<(), ConfigError> {
        let sounds = sounds.compile(class_names, material_names)?;
        let mut loop_patches = Vec::new();
        for (i, p) in sounds.profiles.iter().enumerate() {
            for name in &p.loop_patches {
                let ix = self
                    .cfg
                    .patch(name)
                    .ok_or_else(|| ConfigError::UnknownPatch {
                        patch: name.clone(),
                        used_by: "element-sounds.ron loop_patches".into(),
                    })?;
                loop_patches.push((ix, i as ProfileIx));
            }
        }
        if self.cfg.patches.len() >= usize::from(u16::MAX) {
            return Err(ConfigError::TooManyPatches);
        }
        let patch = self.cfg.patches.len() as PatchIx;
        self.cfg.patches.push(CPatch {
            name: COMPOSED_PATCH.into(),
            bus: Bus::Sfx,
            max_voices: MAX_COMPOSED,
            priority: sounds.voice.priority,
            gain: 1000,
            len: sounds.voice.length_frames,
            min_gap: 0,
            duck: None,
            micro: true,
        });
        self.composition = Some(Composition {
            composer: Composer::new(sounds),
            ready: false,
            patch,
            loop_patches,
            loops: BTreeMap::new(),
        });
        Ok(())
    }

    /// Tells the director that the backend can play all the clips of the element sounds.
    pub fn set_clips_ready(&mut self, ready: bool) {
        if let Some(c) = &mut self.composition {
            c.ready = ready;
        }
    }

    /// Frames elapsed since construction.
    pub fn now(&self) -> u64 {
        self.now
    }

    pub fn stats(&self) -> DirectorStats {
        self.stats
    }

    /// Live one-shot voices.
    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    /// Live one-shot voices of `patch`.
    pub fn voices_of(&self, patch: &str) -> usize {
        self.voices
            .values()
            .filter(|v| self.cfg.patches[usize::from(v.patch)].name == patch)
            .count()
    }

    /// Live simulation/SFX loops (continuous class loops + sustained beds + retreat pulse),
    /// excluding ambience beds and procedural music loops.
    pub fn active_loops(&self) -> usize {
        let class_loops = self.loops.iter().filter(|l| l.is_some()).count();
        let sustained_loops = self.sustained.iter().filter(|s| s.voice.is_some()).count();
        let retreat_loop = usize::from(self.retreat.and_then(|r| r.pulse).is_some());
        class_loops + sustained_loops + retreat_loop + self.composed_loops().count()
    }

    /// Total live simulation/reaction voices (`Bus::Sfx` one-shots + class loops + sustained beds).
    pub fn active_sfx_voices(&self) -> usize {
        let one_shots = self
            .voices
            .values()
            .filter(|v| self.cfg.patches[usize::from(v.patch)].bus == Bus::Sfx)
            .count();
        let class_loops = self.loops.iter().filter(|l| l.is_some()).count();
        let sustained_loops = self.sustained.iter().filter(|s| s.voice.is_some()).count();
        one_shots + class_loops + sustained_loops + self.composed_loops().count()
    }

    fn composed_loops(&self) -> impl Iterator<Item = &ComposedLoop> {
        self.composition.iter().flat_map(|c| c.loops.values())
    }

    /// Patch names of currently active sustained reaction beds.
    pub fn active_sustained_beds(&self) -> Vec<&str> {
        self.sustained
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                s.voice.map(|_| {
                    self.cfg.patches[usize::from(self.cfg.sustained[i].patch)]
                        .name
                        .as_str()
                })
            })
            .collect()
    }

    /// Cumulative linear gain (per mille) across all currently live `Bus::Sfx` voices
    /// (one-shots + class loops + sustained beds), before dynamic bus ceiling scaling.
    pub fn active_sfx_gain_sum(&self) -> u32 {
        let mut sum: u32 = self
            .voices
            .values()
            .filter(|v| self.cfg.patches[usize::from(v.patch)].bus == Bus::Sfx)
            .map(|v| u32::from(v.gain))
            .sum();
        for (i, lv) in self.loops.iter().enumerate() {
            if let Some(lv) = lv
                && matches!(
                    self.cfg.classes[i],
                    Some(CClass::Loop { patch, .. })
                        if self.cfg.patches[usize::from(patch)].bus == Bus::Sfx
                )
            {
                sum = sum.saturating_add(u32::from(lv.gain));
            }
        }
        for (i, st) in self.sustained.iter().enumerate() {
            if let Some(lv) = st.voice
                && self.cfg.patches[usize::from(self.cfg.sustained[i].patch)].bus == Bus::Sfx
            {
                sum = sum.saturating_add(u32::from(lv.gain));
            }
        }
        for l in self.composed_loops() {
            sum = sum.saturating_add(u32::from(l.voice.gain));
        }
        sum
    }

    /// Effective cumulative `Bus::Sfx` gain (per mille) after applying the director's dynamic
    /// loudness ceiling (`sfx_gain_ceiling`).
    pub fn effective_sfx_gain_sum(&self) -> u32 {
        let sum = self.active_sfx_gain_sum();
        let scale = self.sfx_ceiling_scale(sum);
        sum.saturating_mul(u32::from(scale)) / 1000
    }

    /// Enables or disables simulation audio (match / Trial Lab gating).
    ///
    /// When set to `false` (Title backdrop, Lobby, Spellcraft, Wardrobe, World Canvas, Pause,
    /// Settings, or Post-Match modal), all active SFX one-shots, class loops, sustained beds,
    /// and retreat audio are immediately stopped and subsequent sim ticks emit zero SFX.
    pub fn set_sim_active(&mut self, active: bool) {
        if self.sim_active == active {
            return;
        }
        self.sim_active = active;
        if active {
            self.match_ended = false;
        } else {
            self.stop_all_sfx();
        }
    }

    pub fn sim_active(&self) -> bool {
        self.sim_active
    }

    /// Immediately stops all active simulation SFX one-shots, continuous class loops,
    /// sustained reaction beds, retreat audio, and explosion ducking.
    /// Preserves music state, streamed music, ambience beds, and high-priority UI cues.
    pub fn stop_all_sfx(&mut self) {
        self.end_retreat();
        let sfx_ids: Vec<VoiceId> = self
            .voices
            .iter()
            .filter(|(_, v)| {
                let p = &self.cfg.patches[usize::from(v.patch)];
                p.bus == Bus::Sfx && p.priority < 100
            })
            .map(|(id, _)| *id)
            .collect();
        for id in sfx_ids {
            self.voices.remove(&id);
            self.out.push(AudioCommand::Stop { voice: id });
        }
        for slot in &mut self.loops {
            if let Some(lv) = slot.take() {
                self.out.push(AudioCommand::Stop { voice: lv.voice });
            }
        }
        for a in &mut self.acc {
            *a = ClassAcc::default();
        }
        for st in &mut self.sustained {
            if let Some(lv) = st.voice.take() {
                self.out.push(AudioCommand::Stop { voice: lv.voice });
            }
            st.reset();
        }
        if let Some(c) = &mut self.composition {
            c.composer.reset();
            for l in core::mem::take(&mut c.loops).into_values() {
                self.out.push(AudioCommand::Stop {
                    voice: l.voice.voice,
                });
            }
        }
        self.sfx_start_times.clear();
        self.duck = None;
        self.push_buses();
    }

    /// Hands the commands produced so far to `backend`, in order.
    pub fn drain(&mut self, backend: &mut impl AudioBackend) {
        for c in self.out.drain(..) {
            backend.apply(&c);
        }
    }

    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
        self.push_buses();
    }

    /// Enables or disables external streamed-music mode (Music-1 / Audio-Polish).
    ///
    /// When `true`, [`AudioCommand::Music`] state transitions and all combat/UI SFX continue
    /// unchanged, while synthesized ambience beds (`rain`, `cellar_wind`) and procedural score
    /// loops/swells/stings (`drone_menu`, `match_pulse`, `sd_bed`, `chord_swell`,
    /// `sting_victory`, `sting_defeat`) are stopped and suppressed. Passing `false` restores the
    /// procedural fallback beds and current music state's loops cleanly.
    pub fn set_streamed_music(&mut self, active: bool) {
        if self.streamed_music == active {
            return;
        }
        self.streamed_music = active;
        if active {
            for (v, _) in self.beds.drain(..) {
                self.out.push(AudioCommand::Stop { voice: v });
            }
            for (_, v, _) in self.music_loops.drain(..) {
                self.out.push(AudioCommand::Stop { voice: v });
            }
            self.swell_at = None;
            if let Some(m) = &self.cfg.music {
                let mut score_oneshots = Vec::new();
                if let Some((p, _, _)) = m.swell {
                    score_oneshots.push(p);
                }
                if let Some(p) = m.victory {
                    score_oneshots.push(p);
                }
                if let Some(p) = m.defeat {
                    score_oneshots.push(p);
                }
                score_oneshots.extend(m.suppress_with_music.iter().copied());
                if !score_oneshots.is_empty() {
                    let ringing: Vec<VoiceId> = self
                        .voices
                        .iter()
                        .filter(|(_, v)| score_oneshots.contains(&v.patch))
                        .map(|(id, _)| *id)
                        .collect();
                    for id in ringing {
                        self.voices.remove(&id);
                        self.out.push(AudioCommand::Stop { voice: id });
                    }
                }
            }
        } else {
            let (state, transpose) = self.music;
            self.sync_procedural_music(state, transpose, false);
        }
    }

    pub fn streamed_music(&self) -> bool {
        self.streamed_music
    }

    /// One applied sim tick: its stats and events.
    pub fn sim_tick(&mut self, stats: &TickStats, events: &[SimEvent]) {
        // Always honour `MatchEnded` when ending an active match (even if the UI already opened
        // `modal.post_match` on this frame and flipped `sim_active` to `false`), silencing all
        // SFX and transitioning music to Victory / Defeat cleanly.
        if let Some(outcome) = events.iter().find_map(|e| match e {
            SimEvent::MatchEnded { outcome } => Some(*outcome),
            _ => None,
        }) {
            if self.sim_active
                || matches!(self.music.0, MusicState::Match | MusicState::SuddenDeath)
            {
                self.handle_match_ended(outcome);
            }
            return;
        }
        if !self.sim_active || self.match_ended {
            return;
        }
        if let Some(cue) = stats.storm_cue {
            let sound = match cue {
                sim::StormCue::Acid => "quench",
                sim::StormCue::Oil => "flask",
                sim::StormCue::Embers => "gas_flash",
                sim::StormCue::Highest => "foundry_bell",
                sim::StormCue::Lightning => "cloud_discharge",
                sim::StormCue::Meteor => "stamp_shatter",
            };
            if let Some(p) = self.cfg.patch(sound) {
                self.trigger(p, None, None)
            }
        }
        for e in events {
            self.event(e);
        }
        let mut composed_class = None;
        if let Some(c) = self.composition.as_mut().filter(|c| c.ready) {
            c.composer.record(stats);
            composed_class = Some(c.composer.sounds.reaction_class());
        }
        let slots = stats.classes.iter().chain(core::iter::once(&stats.hover));
        for (i, s) in slots.enumerate() {
            if composed_class == Some(i) {
                continue; // The composer plays this class.
            }
            match self.cfg.classes[i] {
                Some(CClass::Loop { .. }) => {
                    let a = &mut self.acc[i];
                    a.count = a.count.saturating_add(u64::from(s.count));
                    a.x_sum = a.x_sum.saturating_add(s.x_sum);
                    a.ticks = a.ticks.saturating_add(1);
                    if i < TickStats::CLASSES && s.count > 0 {
                        let x = centroid(u64::from(s.count), s.x_sum);
                        self.record_sustained_class(i, s.count, x);
                    }
                }
                Some(CClass::Burst { patch, min_count }) if s.count >= min_count => {
                    let x = centroid(u64::from(s.count), s.x_sum);
                    let pos = x.map(|cx| (cx, self.view.y));
                    self.trigger_weighted(patch, pos, None, s.count.min(64));
                }
                _ => {}
            }
        }
        self.retreat_step();
    }

    /// A bolt lit a connected cloud. The renderer sees its extent even if
    /// the cloud was empty or Shock already reached its maximum this tick.
    pub fn cloud_discharge(&mut self, at: sim::Px) {
        if self.sim_active
            && !self.match_ended
            && let Some(patch) = self.cfg.patch("cloud_discharge")
        {
            self.trigger(patch, Some((at.x, at.y)), None);
        }
    }

    pub fn cue(&mut self, cue: &Cue) {
        match cue {
            Cue::Ui(name) => match self.cfg.patch(name) {
                Some(ix) => self.trigger(ix, None, None),
                None => self.stats.unknown_cue += 1,
            },
            Cue::Menu => {
                self.stop_all_sfx();
                self.sudden_death_round = None;
                self.set_music(MusicState::Menu, 0);
            }
            Cue::Lobby => {
                self.stop_all_sfx();
                self.sudden_death_round = None;
                self.set_music(MusicState::Lobby, 0);
            }
            Cue::Crafting => {
                self.stop_all_sfx();
                self.sudden_death_round = None;
                self.set_music(MusicState::Crafting, 0);
            }
            Cue::MusicIntensity(intensity) => {
                self.intensity = *intensity;
                self.sync_intensity();
            }
            Cue::MatchStarted {
                local_team,
                retreat_ticks,
                map,
            } => {
                if self.map != *map {
                    self.map.clone_from(map);
                    self.out.push(AudioCommand::MusicMap { map: map.clone() });
                }
                self.stop_all_sfx();
                self.match_ended = false;
                self.local_team = *local_team;
                self.retreat_ticks = *retreat_ticks;
                self.sudden_death_round = None;
                self.kos_this_turn = 0;
                self.set_music(MusicState::Match, 0);
            }
        }
    }

    /// Ends the frame: updates loops, sustained reaction beds, the ambient bed and ducking from
    /// what arrived since the last frame, then advances the clock and frees finished one-shots.
    pub fn frame(&mut self, view: View) {
        self.view = view;
        self.update_composition();
        self.update_loops();
        self.update_sustained();
        self.update_bed();
        if !self.streamed_music
            && let Some(at) = self.swell_at
            && self.now >= at
            && self.music.0 == MusicState::Menu
            && let Some((p, _, _)) = self.cfg.music.as_ref().and_then(|m| m.swell)
        {
            self.trigger(p, None, None);
            self.schedule_swell();
        }
        if let Some((_, until)) = self.duck
            && self.now >= until
        {
            self.duck = None;
        }
        self.push_buses();
        self.now += 1;
        let now = self.now;
        self.voices.retain(|_, v| v.end > now);
        self.prune_sfx_starts(now);
    }

    // -----------------------------------------------------------------------------------------

    fn handle_match_ended(&mut self, outcome: Outcome) {
        self.stop_all_sfx();
        self.match_ended = true;
        let won = match (outcome, self.local_team) {
            (Outcome::Win(_), None) => true,
            (Outcome::Win(t), Some(me)) => t == me,
            (Outcome::Draw, _) => false,
        };
        let state = if won {
            MusicState::Victory
        } else {
            MusicState::Defeat
        };
        self.set_music(state, 0);
        self.fire_variant(EventKey::MatchEnded, None, None);
    }

    fn event(&mut self, e: &SimEvent) {
        let mut variant = None;
        let (key, pos) = match e {
            SimEvent::PhaseChanged { phase, round, .. } => {
                self.phase_changed(*phase, *round);
                (EventKey::Phase(*phase), None)
            }
            SimEvent::WindChanged { .. } => (EventKey::WindChanged, None),
            SimEvent::TurnBegan { .. } => {
                self.kos_this_turn = 0;
                (EventKey::TurnBegan, None)
            }
            SimEvent::InputRejected { .. } => (EventKey::InputRejected, None),
            SimEvent::Cast { .. } => (EventKey::Cast, None),
            SimEvent::SwiftCast { .. } => (EventKey::SwiftCast, None),
            SimEvent::BodySpawned { at, .. } => (EventKey::BodySpawned, Some((at.x, at.y))),
            SimEvent::Impact { at, .. } => (EventKey::Impact, Some((at.x, at.y))),
            SimEvent::Explosion { at, .. } => (EventKey::Explosion, Some((at.x, at.y))),
            SimEvent::Damage { kind, at, .. } => (EventKey::Damage(*kind), Some((at.x, at.y))),
            SimEvent::StainChanged { .. } => (EventKey::StainChanged, None),
            SimEvent::StatusApplied { .. } => (EventKey::StatusApplied, None),
            SimEvent::Knockout { at, .. } => {
                self.kos_this_turn = self.kos_this_turn.saturating_add(1);
                if self.kos_this_turn >= 2 {
                    self.fire(EventKey::MultiKill, None);
                }
                (EventKey::Knockout, Some((at.x, at.y)))
            }
            SimEvent::RingOut { at, .. } => (EventKey::RingOut, Some((at.x, at.y))),
            SimEvent::Footstep { mat, at, .. } => {
                variant = Some(mat.0);
                (EventKey::Footstep, Some((at.x, at.y)))
            }
            SimEvent::Landed { mat, at, .. } => {
                variant = Some(mat.0);
                (EventKey::Landed, Some((at.x, at.y)))
            }
            SimEvent::SuddenDeath { round } => {
                self.sudden_death_round = Some(*round);
                self.set_music(MusicState::SuddenDeath, 0);
                (EventKey::SuddenDeath, None)
            }
            SimEvent::Stamp {
                kind, at, to, mat, ..
            } => {
                variant = Some(mat.0);
                let mx = at.x / 2 + to.x / 2 + ((at.x & 1) + (to.x & 1)) / 2;
                let my = at.y / 2 + to.y / 2 + ((at.y & 1) + (to.y & 1)) / 2;
                (EventKey::Stamp(*kind), Some((mx, my)))
            }
            SimEvent::MatchEnded { outcome } => {
                self.handle_match_ended(*outcome);
                return;
            }
            SimEvent::SupportLost { at, bell, .. } => {
                let pos = Some((at.x, at.y));
                if *bell {
                    self.fire(EventKey::FoundryBell, pos);
                }
                (EventKey::SupportLost, pos)
            }
            // The knockout of the same tick is heard already.
            SimEvent::Respawned { .. } | SimEvent::LifeTaken { .. } => return,
        };
        self.record_sustained_event(key, pos);
        self.fire_variant(key, pos, variant);
    }

    /// Triggers every patch mapped to `key`, in authoring order.
    fn fire(&mut self, key: EventKey, pos: Option<(i32, i32)>) {
        self.fire_variant(key, pos, None);
    }

    fn fire_variant(&mut self, key: EventKey, pos: Option<(i32, i32)>, variant: Option<u8>) {
        let mut i = self.cfg.events.partition_point(|&(k, _)| k < key);
        while let Some(&(k, patch)) = self.cfg.events.get(i) {
            if k != key {
                break;
            }
            self.trigger(patch, pos, variant);
            i += 1;
        }
    }

    fn phase_changed(&mut self, phase: TurnPhase, round: u16) {
        if phase == TurnPhase::Retreat {
            self.start_retreat();
        } else {
            self.end_retreat();
        }
        // The sudden-death ostinato climbs half a step every 2 rounds (UA §2.4).
        if let Some(sd) = self.sudden_death_round
            && self.music.0 == MusicState::SuddenDeath
        {
            let t = (round.saturating_sub(sd) / 2).min(SD_MAX_TRANSPOSE) as u8;
            self.set_music(MusicState::SuddenDeath, t);
        }
    }

    fn start_retreat(&mut self) {
        let Some(r) = self.cfg.retreat else { return };
        if self.retreat.is_some() {
            return;
        }
        let pulse = r.pulse.map(|p| self.start_loop(p, self.patch_gain(p), 0));
        self.retreat = Some(RetreatClock {
            elapsed: 0,
            next: 0,
            pulse,
        });
    }

    fn end_retreat(&mut self) {
        let Some(clock) = self.retreat.take() else {
            return;
        };
        if let Some(v) = clock.pulse {
            self.out.push(AudioCommand::Stop { voice: v });
        }
        // Cut a watch tick still ringing, so the sound ends with the phase.
        if let Some(r) = self.cfg.retreat {
            let ringing: Vec<VoiceId> = self
                .voices
                .iter()
                .filter(|(_, v)| v.patch == r.tick)
                .map(|(id, _)| *id)
                .collect();
            for id in ringing {
                self.voices.remove(&id);
                self.out.push(AudioCommand::Stop { voice: id });
            }
        }
    }

    /// After a sim tick's events: sounds a due watch tick, then advances the retreat clock.
    fn retreat_step(&mut self) {
        let (Some(r), Some(mut clock)) = (self.cfg.retreat, self.retreat) else {
            return;
        };
        if clock.elapsed >= clock.next {
            self.trigger(r.tick, None, None);
            let remaining = self.retreat_ticks.saturating_sub(clock.elapsed);
            let step = if remaining <= u32::from(r.final_window) {
                r.final_interval
            } else {
                r.interval
            };
            clock.next = clock.elapsed.saturating_add(u32::from(step));
        }
        clock.elapsed = clock.elapsed.saturating_add(1);
        self.retreat = Some(clock);
    }

    fn set_music(&mut self, state: MusicState, transpose: u8) {
        if self.music == (state, transpose) {
            return;
        }
        let entering = self.music.0 != state;
        self.music = (state, transpose);
        self.out.push(AudioCommand::Music { state, transpose });
        self.sync_intensity();
        if self.streamed_music {
            return;
        }
        self.sync_procedural_music(state, transpose, entering);
    }

    /// Sends the effective intensity when it changes. Sudden death always gets every layer.
    fn sync_intensity(&mut self) {
        let intensity = if self.music.0 == MusicState::SuddenDeath {
            MusicIntensity::Critical
        } else {
            self.intensity
        };
        if self.sent_intensity != Some(intensity) {
            self.sent_intensity = Some(intensity);
            self.out.push(AudioCommand::MusicIntensity { intensity });
        }
    }

    fn sync_procedural_music(&mut self, state: MusicState, transpose: u8, entering: bool) {
        let Some(m) = self.cfg.music.clone() else {
            return;
        };
        let want: &[PatchIx] = match state {
            MusicState::Menu | MusicState::Lobby => &m.menu,
            MusicState::Crafting => &m.crafting,
            MusicState::Match => &m.in_match,
            MusicState::SuddenDeath => &m.sudden_death,
            MusicState::Silent | MusicState::Victory | MusicState::Defeat => &[],
        };
        let semis = |p: PatchIx| {
            if m.transposed.contains(&p) {
                transpose
            } else {
                0
            }
        };
        // Stop loops leaving the state, or whose transposition changed.
        let mut keep = Vec::new();
        for (p, v, t) in core::mem::take(&mut self.music_loops) {
            if want.contains(&p) && t == semis(p) {
                keep.push((p, v, t));
            } else {
                self.out.push(AudioCommand::Stop { voice: v });
            }
        }
        self.music_loops = keep;
        for &p in want {
            if !self.music_loops.iter().any(|&(q, _, _)| q == p) {
                let t = semis(p);
                let v = self.start_loop_semis(p, self.patch_gain(p), t);
                self.music_loops.push((p, v, t));
            }
        }
        if entering {
            let sting = match state {
                MusicState::Victory => m.victory,
                MusicState::Defeat => m.defeat,
                _ => None,
            };
            if let Some(p) = sting {
                self.trigger(p, None, None);
            }
        }
        self.swell_at = None;
        if state == MusicState::Menu {
            self.schedule_swell();
        }
    }

    /// Next menu swell: a fixed, well-spread walk through `every` (no randomness, so the
    /// command log stays deterministic).
    fn schedule_swell(&mut self) {
        let Some((_, lo, hi)) = self.cfg.music.as_ref().and_then(|m| m.swell) else {
            return;
        };
        self.swell_seq = self.swell_seq.wrapping_add(1);
        let span = u32::from(hi - lo) + 1;
        let step = (self.swell_seq.wrapping_mul(2_654_435_761) >> 7) % span;
        self.swell_at = Some(self.now + u64::from(lo) + u64::from(step));
    }

    fn patch_gain(&self, p: PatchIx) -> u16 {
        self.cfg.patches[usize::from(p)].gain
    }

    /// Pan per mille for world column `x`: `dx / (0.6 · width)`, clamped (UA §2.1).
    fn pan(&self, x: Option<i32>) -> i16 {
        let Some(x) = x else { return 0 };
        if self.view.width == 0 {
            return 0;
        }
        let dx = i64::from(x) - i64::from(self.view.x);
        let p = dx * 10_000 / (6 * i64::from(self.view.width));
        p.clamp(-PAN_MAX, PAN_MAX) as i16
    }

    /// Distance attenuation and offscreen culling of a positioned sound (`Space`).
    /// Returns `None` when the sound is culled far offscreen; unpositioned sounds (`None`) are
    /// never attenuated or culled (`Some(1000)`).
    fn spatial_and_cull(&self, patch: PatchIx, pos: Option<(i32, i32)>) -> Option<u16> {
        let Some((x, y)) = pos else {
            return Some(1000);
        };
        let sp = self.cfg.space;
        let w = i64::from(self.view.width);
        if w == 0 {
            return Some(1000);
        }
        let lerp = |from: i64, to: i64, t: i64, span: i64| from + (to - from) * t / span;
        let (near, far) = (i64::from(sp.zoom_near), i64::from(sp.zoom_far));
        let zoom = if w <= near {
            1000
        } else if w >= far {
            i64::from(sp.zoom_gain)
        } else {
            lerp(1000, i64::from(sp.zoom_gain), w - near, far - near)
        };
        let dx = (i64::from(x) - i64::from(self.view.x)).abs();
        let h = i64::from(self.view.height);
        let dy = if h > 0 {
            (i64::from(y) - i64::from(self.view.y)).abs()
        } else {
            0
        };
        // Normalized viewport distance in per-mille (500 = screen edge, 1000 = 1 viewport away).
        let nx = dx.saturating_mul(1000) / w;
        let ny = if h > 0 {
            dy.saturating_mul(1000) / h
        } else {
            0
        };
        let norm_d = nx.max(ny);

        let is_micro = self.cfg.patches[usize::from(patch)].micro;
        let cull_pct = if is_micro && sp.micro_cull_pct > 0 {
            sp.micro_cull_pct
        } else {
            sp.cull_pct
        };
        if cull_pct > 0 {
            let cull_at = i64::from(cull_pct) * 10;
            if norm_d >= cull_at {
                return None;
            }
            if is_micro && sp.micro_cull_pct > 50 && norm_d > 500 {
                // Smoothly taper micro-reactions from full at the screen edge to 0 at cull_at.
                let off = lerp(1000, 0, norm_d - 500, (cull_at - 500).max(1)).clamp(0, 1000);
                if off == 0 {
                    return None;
                }
                return Some((zoom * off / 1000) as u16);
            }
        }

        // Standard roll-off: on screen within half-view of centre; full roll-off at 1 view.
        let half = (w / 2).max(1);
        let off = if ny <= nx {
            if dx <= half {
                1000
            } else if dx >= w {
                i64::from(sp.offscreen_gain)
            } else {
                lerp(1000, i64::from(sp.offscreen_gain), dx - half, w - half)
            }
        } else if norm_d <= 500 {
            1000
        } else if norm_d >= 1000 {
            i64::from(sp.offscreen_gain)
        } else {
            lerp(1000, i64::from(sp.offscreen_gain), norm_d - 500, 500)
        };
        Some((zoom * off / 1000) as u16)
    }

    fn alloc_voice(&mut self) -> VoiceId {
        let v = VoiceId(self.next_voice);
        self.next_voice = self.next_voice.wrapping_add(1);
        v
    }

    fn start_loop(&mut self, patch: PatchIx, gain: u16, pan: i16) -> VoiceId {
        self.start_loop_at(patch, gain, pan, 0)
    }

    fn start_loop_semis(&mut self, patch: PatchIx, gain: u16, semitones: u8) -> VoiceId {
        self.start_loop_at(patch, gain, 0, semitones)
    }

    fn start_loop_at(&mut self, patch: PatchIx, gain: u16, pan: i16, semitones: u8) -> VoiceId {
        let voice = self.alloc_voice();
        let p = &self.cfg.patches[usize::from(patch)];
        if let Some(clip) = self.loop_clip_of_patch(patch) {
            self.out.push(AudioCommand::PlayClips {
                voice,
                bus: p.bus,
                gain,
                pan,
                looping: true,
                clips: vec![clip],
            });
            return voice;
        }
        self.out.push(AudioCommand::Play {
            voice,
            patch: p.name.clone(),
            bus: p.bus,
            gain,
            pan,
            looping: true,
            variant: None,
            semitones,
        });
        voice
    }

    fn prune_sfx_starts(&mut self, now: u64) {
        while let Some(&t) = self.sfx_start_times.front() {
            if now >= t.saturating_add(RATE_WINDOW_FRAMES) {
                self.sfx_start_times.pop_front();
            } else {
                break;
            }
        }
    }

    /// Starts a one-shot of `patch` at `pos`, applying mute, offscreen culling, sustained-bed
    /// aggregation, gap, global rate cap, caps/stealing, and crowd ducking.
    fn trigger(&mut self, patch: PatchIx, pos: Option<(i32, i32)>, variant: Option<u8>) {
        self.trigger_weighted(patch, pos, variant, 1);
    }

    fn trigger_weighted(
        &mut self,
        patch: PatchIx,
        pos: Option<(i32, i32)>,
        variant: Option<u8>,
        weight: u32,
    ) {
        if self.settings.muted {
            self.stats.dropped_muted += 1;
            return;
        }
        if self.streamed_music
            && self
                .cfg
                .music
                .as_ref()
                .is_some_and(|m| m.suppress_with_music.contains(&patch))
        {
            return;
        }
        let Some(spatial) = self.spatial_and_cull(patch, pos) else {
            self.stats.dropped_culled += 1;
            return;
        };
        let x = pos.map(|(px, _)| px);
        // Feed any sustained category bound to this patch; once engaged, suppress repetitive
        // one-shot retriggers in favour of the single warm sustained bed.
        if self.record_sustained_patch(patch, weight.max(1), x) {
            self.stats.suppressed_sustained += 1;
            return;
        }
        let Some((voice, gain)) = self.admit(patch, spatial) else {
            return;
        };
        let p = &self.cfg.patches[usize::from(patch)];
        self.out.push(AudioCommand::Play {
            voice,
            patch: p.name.clone(),
            bus: p.bus,
            gain,
            pan: self.pan(x),
            looping: false,
            variant,
            semitones: 0,
        });
        self.duck_after_start(patch);
    }

    /// Applies the gap, the start rate, the voice limits and the crowd attenuation to a new
    /// one-shot. Returns its voice and its gain, or `None` if the director drops it.
    fn admit(&mut self, patch: PatchIx, spatial: u16) -> Option<(VoiceId, u16)> {
        let now = self.now;
        let p = &self.cfg.patches[usize::from(patch)];
        let (bus, cap, priority, min_gap) = (p.bus, p.max_voices, p.priority, p.min_gap);
        if let Some(&last) = self.last_start.get(&patch)
            && now < last + u64::from(min_gap)
        {
            self.stats.dropped_gap += 1;
            return None;
        }
        // Global per-second SFX rate limit (UI, retreat tick, KO bell, stings bypass).
        let rate_limited = bus == Bus::Sfx && priority < HIGH_PRIORITY;
        if rate_limited && self.cfg.max_starts_per_sec > 0 {
            self.prune_sfx_starts(now);
            if self.sfx_start_times.len() >= usize::from(self.cfg.max_starts_per_sec) {
                self.stats.dropped_rate += 1;
                return None;
            }
        }
        // Per-patch cap: steal this patch's oldest voice not started this frame.
        let mine = self.voices.values().filter(|v| v.patch == patch).count();
        if mine >= usize::from(cap) {
            let victim = self
                .voices
                .iter()
                .filter(|(_, v)| v.patch == patch && v.start < now)
                .min_by_key(|(id, v)| (v.start, **id))
                .map(|(id, _)| *id);
            match victim {
                Some(id) => self.steal(id),
                None => {
                    self.stats.dropped_cap += 1;
                    return None;
                }
            }
        }
        // Global budget: steal the lowest-priority, oldest voice not above the newcomer.
        if self.voices.len() >= usize::from(self.cfg.max_voices) {
            let cfg = &self.cfg;
            let victim = self
                .voices
                .iter()
                .filter(|(_, v)| {
                    v.start < now && cfg.patches[usize::from(v.patch)].priority <= priority
                })
                .min_by_key(|(id, v)| (cfg.patches[usize::from(v.patch)].priority, v.start, **id))
                .map(|(id, _)| *id);
            match victim {
                Some(id) => self.steal(id),
                None => {
                    self.stats.dropped_cap += 1;
                    return None;
                }
            }
        }
        // Smooth crowd ducking: attenuate new SFX by `1 / sqrt(active_sfx + 1)` as voices stack.
        let crowd_scale = if self.cfg.sfx_crowd_duck && rate_limited {
            let n = self.active_sfx_voices().saturating_add(1) as u64;
            inv_sqrt_milli(n)
        } else {
            1000
        };
        let voice = self.alloc_voice();
        let p = &self.cfg.patches[usize::from(patch)];
        let gain =
            (u64::from(p.gain) * u64::from(spatial) / 1000 * u64::from(crowd_scale) / 1000) as u16;
        self.voices.insert(
            voice,
            Voice {
                patch,
                start: now,
                end: now + u64::from(p.len),
                gain,
            },
        );
        self.last_start.insert(patch, now);
        if rate_limited && self.cfg.max_starts_per_sec > 0 {
            self.sfx_start_times.push_back(now);
        }
        self.stats.played += 1;
        Some((voice, gain))
    }

    /// Applies the ambience duck of `patch` and the loudness ceiling after a start.
    fn duck_after_start(&mut self, patch: PatchIx) {
        let now = self.now;
        let p = &self.cfg.patches[usize::from(patch)];
        if let Some((level, frames)) = p.duck {
            let until = now + u64::from(frames);
            self.duck = Some(match self.duck {
                Some((l, u)) => (l.min(level), u.max(until)),
                None => (level, until),
            });
            self.push_buses();
        } else if self.cfg.sfx_gain_ceiling > 0 && p.bus == Bus::Sfx {
            self.push_buses();
        }
    }

    /// Starts and continues the composed sounds of this frame.
    fn update_composition(&mut self) {
        let now = self.now;
        let Some(c) = &mut self.composition else {
            return;
        };
        let patch = c.patch;
        for a in c.composer.step(now) {
            // A voice that ended or lost its place starts again.
            let live = a.voice.filter(|v| self.voices.contains_key(v));
            let spatial = self.spatial_and_cull(patch, Some(a.position));
            let (Some(voice), Some(_)) = (live, spatial) else {
                self.start_composed(patch, a.number, a.rank, a.position, a.clips);
                continue;
            };
            let len = u64::from(self.cfg.patches[usize::from(patch)].len);
            let pan = self.pan(Some(a.position.0));
            if let Some(v) = self.voices.get_mut(&voice) {
                v.end = now + len;
                self.out.push(AudioCommand::AddClips {
                    voice,
                    bus: Bus::Sfx,
                    gain: v.gain,
                    pan,
                    clips: a.clips,
                });
            }
        }
        self.update_composed_loops();
    }

    fn start_composed(
        &mut self,
        patch: PatchIx,
        number: u32,
        rank: u16,
        position: (i32, i32),
        clips: Vec<ClipStart>,
    ) {
        if clips.is_empty() {
            return;
        }
        if self.settings.muted {
            self.stats.dropped_muted += 1;
            return;
        }
        let Some(spatial) = self.spatial_and_cull(patch, Some(position)) else {
            self.stats.dropped_culled += 1;
            return;
        };
        // The most important episodes keep their voices.
        let mine = self.voices.iter().filter(|(_, v)| v.patch == patch);
        if mine.clone().count() >= usize::from(MAX_COMPOSED)
            && let Some(c) = &self.composition
        {
            let smallest = mine
                .map(|(id, _)| (c.composer.rank_of_voice(*id), *id))
                .min();
            match smallest {
                Some((r, id)) if r < rank => self.steal(id),
                _ => {
                    self.stats.dropped_cap += 1;
                    return;
                }
            }
        }
        let Some((voice, gain)) = self.admit(patch, spatial) else {
            return;
        };
        self.out.push(AudioCommand::PlayClips {
            voice,
            bus: Bus::Sfx,
            gain,
            pan: self.pan(Some(position.0)),
            looping: false,
            clips,
        });
        self.duck_after_start(patch);
        let now = self.now;
        if let Some(c) = &mut self.composition {
            c.composer.started(number, voice, now);
        }
    }

    /// The loops that no director patch plays: they start with an episode and stop after it.
    fn update_composed_loops(&mut self) {
        let now = self.now;
        let Some(c) = &self.composition else { return };
        let patch = c.patch;
        let count = c.composer.sounds.profiles.len() as ProfileIx;
        let keys = (0..count)
            .flat_map(|p| [ClipRole::Loop, ClipRole::Flow, ClipRole::Rush].map(|role| (p, role)));
        for (profile, role) in keys {
            let Some(c) = &self.composition else { return };
            if role == ClipRole::Loop && c.loop_patches.iter().any(|&(_, p)| p == profile) {
                continue;
            }
            let Some(clip) = loop_clip(&c.composer, profile, role) else {
                continue;
            };
            let level = c.composer.loop_level(profile, role, now);
            let current = c.loops.get(&(profile, role)).copied();
            let next = match (level, current) {
                (None, None) => continue,
                (Some((level, position)), current) => {
                    let spatial = self.spatial_and_cull(patch, Some(position)).unwrap_or(0);
                    let target = (u32::from(level) * u32::from(spatial) / 1000) as u16;
                    let pan = self.pan(Some(position.0));
                    let step = 1000 / COMPOSED_LOOP_ATTACK;
                    match current {
                        None => {
                            let voice = self.alloc_voice();
                            let gain = target.min(step);
                            self.out.push(AudioCommand::PlayClips {
                                voice,
                                bus: Bus::Sfx,
                                gain,
                                pan,
                                looping: true,
                                clips: vec![clip],
                            });
                            LoopVoice {
                                voice,
                                gain,
                                pan,
                                x: position.0,
                            }
                        }
                        Some(l) => LoopVoice {
                            gain: target.clamp(
                                l.voice.gain.saturating_sub(step),
                                l.voice.gain.saturating_add(step),
                            ),
                            pan,
                            x: position.0,
                            ..l.voice
                        },
                    }
                }
                (None, Some(l)) => {
                    let (gain, frame) = l.ended.unwrap_or((l.voice.gain, now));
                    let left = COMPOSED_LOOP_TAIL.saturating_sub(now - frame);
                    if left == 0 {
                        self.out.push(AudioCommand::Stop {
                            voice: l.voice.voice,
                        });
                        if let Some(c) = &mut self.composition {
                            c.loops.remove(&(profile, role));
                        }
                        continue;
                    }
                    LoopVoice {
                        gain: (u64::from(gain) * left / COMPOSED_LOOP_TAIL) as u16,
                        ..l.voice
                    }
                }
            };
            let ended = match (level, current) {
                (None, Some(l)) => l.ended.or(Some((l.voice.gain, now))),
                _ => None,
            };
            if let Some(l) = current
                && (l.voice.gain != next.gain || (next.pan - l.voice.pan).abs() >= PARAM_PAN_STEP)
            {
                self.out.push(AudioCommand::Param {
                    voice: next.voice,
                    gain: next.gain,
                    pan: next.pan,
                });
            }
            if let Some(c) = &mut self.composition {
                let next = ComposedLoop { voice: next, ended };
                c.loops.insert((profile, role), next);
            }
        }
    }

    /// The level of a loop patch during an episode that changes it, in per mille.
    fn target_loop_level(&self, patch: PatchIx) -> u16 {
        self.composition
            .as_ref()
            .and_then(|c| {
                let &(_, profile) = c.loop_patches.iter().find(|&&(p, _)| p == patch)?;
                c.composer.loop_level(profile, ClipRole::Loop, self.now)
            })
            .map_or(1000, |(level, _)| level)
    }

    /// The clip that replaces the synthesized loop `patch`.
    fn loop_clip_of_patch(&self, patch: PatchIx) -> Option<ClipStart> {
        let c = self.composition.as_ref().filter(|c| c.ready)?;
        let &(_, profile) = c.loop_patches.iter().find(|&&(p, _)| p == patch)?;
        loop_clip(&c.composer, profile, ClipRole::Loop)
    }

    /// Records a discrete trigger for any sustained rule that lists `patch` in `sources`.
    /// Returns `true` if the one-shot should be suppressed because the sustained bed is engaged.
    fn record_sustained_patch(&mut self, patch: PatchIx, weight: u32, x: Option<i32>) -> bool {
        let mut suppressed = false;
        let now = self.now;
        for i in 0..self.cfg.sustained.len() {
            if !self.cfg.sustained[i].sources.contains(&patch) {
                continue;
            }
            let rule = &self.cfg.sustained[i];
            let st = &mut self.sustained[i];
            Self::push_sustained_hit(rule, st, now, weight, x);
            if st.engaged {
                suppressed = true;
            }
        }
        suppressed
    }

    fn record_sustained_event(&mut self, key: EventKey, pos: Option<(i32, i32)>) {
        let now = self.now;
        for i in 0..self.cfg.sustained.len() {
            if !self.cfg.sustained[i].events.contains(&key) {
                continue;
            }
            let patch = self.cfg.sustained[i].patch;
            if self.spatial_and_cull(patch, pos).is_none() {
                continue;
            }
            let x = pos.map(|(px, _)| px);
            let rule = &self.cfg.sustained[i];
            let st = &mut self.sustained[i];
            Self::push_sustained_hit(rule, st, now, 1, x);
        }
    }

    fn record_sustained_class(&mut self, class_ix: usize, count: u32, x: Option<i32>) {
        let now = self.now;
        for i in 0..self.cfg.sustained.len() {
            if !self.cfg.sustained[i].classes.contains(&class_ix) {
                continue;
            }
            let patch = self.cfg.sustained[i].patch;
            if self
                .spatial_and_cull(patch, x.map(|cx| (cx, self.view.y)))
                .is_none()
            {
                continue;
            }
            let rule = &self.cfg.sustained[i];
            let st = &mut self.sustained[i];
            if st.last_class_frame != Some(now) {
                if st.last_class_frame.is_some_and(|prev| now <= prev + 2) {
                    st.class_streak = st.class_streak.saturating_add(1);
                } else {
                    st.class_streak = 1;
                }
                st.last_class_frame = Some(now);
            }
            let w = (count / 16).max(1).min(rule.full_activity);
            st.frame_class_weight = st
                .frame_class_weight
                .saturating_add(w)
                .min(rule.full_activity.saturating_mul(2));
            st.last_active = Some(now);
            if let Some(cx) = x {
                st.frame_x_sum = st.frame_x_sum.saturating_add(i64::from(cx));
                st.frame_x_count = st.frame_x_count.saturating_add(1);
            }
            if rule.class_sustain_frames > 0 && st.class_streak >= rule.class_sustain_frames {
                st.engaged = true;
            }
        }
    }

    fn push_sustained_hit(
        rule: &config::CSustained,
        st: &mut SustainedState,
        now: u64,
        weight: u32,
        x: Option<i32>,
    ) {
        let win = u64::from(rule.window_frames);
        while let Some(&(t, w)) = st.hits.front() {
            if now >= t.saturating_add(win) {
                st.hits.pop_front();
                st.weight_sum = st.weight_sum.saturating_sub(w);
            } else {
                break;
            }
        }
        let max_frame_w = rule.full_activity.saturating_mul(2);
        if let Some(back) = st.hits.back_mut()
            && back.0 == now
        {
            let prev = back.1;
            let next = prev.saturating_add(weight).min(max_frame_w);
            back.1 = next;
            st.weight_sum = st.weight_sum.saturating_add(next - prev);
        } else {
            if st.hits.len() >= MAX_SUSTAINED_HITS
                && let Some((_, old_w)) = st.hits.pop_front()
            {
                st.weight_sum = st.weight_sum.saturating_sub(old_w);
            }
            let w = weight.min(max_frame_w);
            st.hits.push_back((now, w));
            st.weight_sum = st.weight_sum.saturating_add(w);
        }
        st.last_active = Some(now);
        if let Some(cx) = x {
            st.frame_x_sum = st.frame_x_sum.saturating_add(i64::from(cx));
            st.frame_x_count = st.frame_x_count.saturating_add(1);
        }
        if st.hits.len() >= usize::from(rule.threshold) {
            st.engaged = true;
        }
    }

    /// True if `patch` is a source of any currently engaged sustained bed.
    fn is_suppressed_by_sustained(&self, patch: PatchIx) -> bool {
        self.cfg
            .sustained
            .iter()
            .zip(&self.sustained)
            .any(|(r, st)| st.engaged && r.sources.contains(&patch))
    }

    fn steal(&mut self, id: VoiceId) {
        self.voices.remove(&id);
        self.stats.stolen += 1;
        self.out.push(AudioCommand::Stop { voice: id });
    }

    fn update_loops(&mut self) {
        for i in 0..SLOTS {
            let Some(CClass::Loop {
                patch,
                full,
                attack,
                release,
            }) = self.cfg.classes[i]
            else {
                continue;
            };
            let acc = core::mem::take(&mut self.acc[i]);
            // No sim tick this frame (paused, menu, waiting on input): hold the loop.
            if acc.ticks == 0 {
                continue;
            }
            let suppressed = self.is_suppressed_by_sustained(patch);
            let avg = acc.count / u64::from(acc.ticks);
            let level = if suppressed {
                0
            } else {
                (avg.saturating_mul(1000) / u64::from(full)).min(1000)
            };
            let x = centroid(acc.count, acc.x_sum);
            // An empty tick has no centroid: attenuate as last heard while fading.
            let at = x.or(self.loops[i].map(|l| l.x));
            let spatial = self
                .spatial_and_cull(patch, at.map(|cx| (cx, self.view.y)))
                .unwrap_or(0);
            let reaction = self.target_loop_level(patch);
            let target = (level * u64::from(self.patch_gain(patch)) / 1000 * u64::from(spatial)
                / 1000
                * u64::from(reaction)
                / 1000) as u16;
            let eff_release = if suppressed || reaction < 1000 {
                release.max(SUSTAINED_CROSSFADE_RELEASE)
            } else {
                release
            };
            match self.loops[i] {
                None if target > 0 => {
                    let gain = target.min(attack);
                    let pan = self.pan(x);
                    let voice = self.start_loop(patch, gain, pan);
                    let x = x.unwrap_or(self.view.x);
                    self.loops[i] = Some(LoopVoice {
                        voice,
                        gain,
                        pan,
                        x,
                    });
                }
                None => {}
                Some(mut lv) => {
                    let gain = if target > lv.gain {
                        lv.gain.saturating_add(attack).min(target)
                    } else {
                        lv.gain.saturating_sub(eff_release).max(target)
                    };
                    if gain == 0 {
                        self.out.push(AudioCommand::Stop { voice: lv.voice });
                        self.loops[i] = None;
                        continue;
                    }
                    // An empty tick has no centroid: keep the old pan while fading.
                    let pan = if x.is_some() { self.pan(x) } else { lv.pan };
                    let reached = gain == target && gain != lv.gain;
                    if gain.abs_diff(lv.gain) >= PARAM_GAIN_STEP
                        || (pan - lv.pan).abs() >= PARAM_PAN_STEP
                        || reached
                    {
                        lv.gain = gain;
                        lv.pan = pan;
                        lv.x = at.unwrap_or(lv.x);
                        self.out.push(AudioCommand::Param {
                            voice: lv.voice,
                            gain,
                            pan,
                        });
                    }
                    self.loops[i] = Some(lv);
                }
            }
        }
    }

    fn update_sustained(&mut self) {
        let now = self.now;
        for i in 0..self.cfg.sustained.len() {
            let (patch, win, full, max_gain, attack, release, hold) = {
                let r = &self.cfg.sustained[i];
                (
                    r.patch,
                    u64::from(r.window_frames),
                    r.full_activity,
                    r.max_gain,
                    r.attack,
                    r.release,
                    u64::from(r.hold_frames),
                )
            };

            let (x, engaged, recent_active, activity, prev_voice) = {
                let st = &mut self.sustained[i];
                while let Some(&(t, w)) = st.hits.front() {
                    if now >= t.saturating_add(win) {
                        st.hits.pop_front();
                        st.weight_sum = st.weight_sum.saturating_sub(w);
                    } else {
                        break;
                    }
                }
                let x = (st.frame_x_count > 0)
                    .then(|| (st.frame_x_sum / i64::from(st.frame_x_count)) as i32);
                st.frame_x_sum = 0;
                st.frame_x_count = 0;
                let class_w = core::mem::take(&mut st.frame_class_weight);
                let recent_active = st
                    .last_active
                    .is_some_and(|t| now <= t.saturating_add(hold));
                let cur_activity = st.weight_sum.saturating_add(class_w);
                if cur_activity > 0 {
                    st.held_activity = cur_activity;
                } else if !recent_active {
                    st.held_activity = 0;
                    st.class_streak = 0;
                }
                let activity = if cur_activity > 0 {
                    cur_activity
                } else if recent_active {
                    st.held_activity
                } else {
                    0
                };
                (x, st.engaged, recent_active, activity, st.voice)
            };

            let at = x.or(prev_voice.map(|l| l.x));
            let reaction = self.target_loop_level(patch);
            let release = if reaction < 1000 {
                release.max(SUSTAINED_CROSSFADE_RELEASE)
            } else {
                release
            };
            let target = if engaged && recent_active && !self.settings.muted && self.sim_active {
                let level =
                    (u64::from(activity).saturating_mul(1000) / u64::from(full)).clamp(250, 1000);
                let spatial = self
                    .spatial_and_cull(patch, at.map(|cx| (cx, self.view.y)))
                    .unwrap_or(0);
                (level * u64::from(max_gain) / 1000 * u64::from(self.patch_gain(patch)) / 1000
                    * u64::from(spatial)
                    / 1000
                    * u64::from(reaction)
                    / 1000) as u16
            } else {
                0
            };

            match prev_voice {
                None if target > 0 => {
                    let gain = target.min(attack).max(1);
                    let pan = self.pan(x);
                    let voice = self.start_loop(patch, gain, pan);
                    let lx = x.unwrap_or(self.view.x);
                    self.sustained[i].voice = Some(LoopVoice {
                        voice,
                        gain,
                        pan,
                        x: lx,
                    });
                }
                None => {
                    if !recent_active {
                        self.sustained[i].engaged = false;
                        self.sustained[i].class_streak = 0;
                    }
                }
                Some(mut lv) => {
                    let gain = if target > lv.gain {
                        lv.gain.saturating_add(attack).min(target)
                    } else {
                        lv.gain.saturating_sub(release).max(target)
                    };
                    if gain == 0 {
                        self.out.push(AudioCommand::Stop { voice: lv.voice });
                        self.sustained[i].voice = None;
                        if !recent_active {
                            self.sustained[i].engaged = false;
                            self.sustained[i].class_streak = 0;
                        }
                        continue;
                    }
                    let pan = if x.is_some() { self.pan(x) } else { lv.pan };
                    let reached = gain == target && gain != lv.gain;
                    if gain.abs_diff(lv.gain) >= PARAM_GAIN_STEP
                        || (pan - lv.pan).abs() >= PARAM_PAN_STEP
                        || reached
                    {
                        lv.gain = gain;
                        lv.pan = pan;
                        lv.x = at.unwrap_or(lv.x);
                        self.out.push(AudioCommand::Param {
                            voice: lv.voice,
                            gain,
                            pan,
                        });
                    }
                    self.sustained[i].voice = Some(lv);
                }
            }
        }
    }

    fn update_bed(&mut self) {
        if self.streamed_music {
            return;
        }
        let Some((beds, muffle)) = self.cfg.ambience.clone() else {
            return;
        };
        for (i, bed) in beds.into_iter().enumerate() {
            let base = self.patch_gain(bed);
            let gain = if self.view.underground {
                (u32::from(base) * u32::from(muffle) / 1000) as u16
            } else {
                base
            };
            match self.beds.get(i).copied() {
                None => {
                    let v = self.start_loop(bed, gain, 0);
                    self.beds.push((v, gain));
                }
                Some((v, g)) if g != gain => {
                    self.out.push(AudioCommand::Param {
                        voice: v,
                        gain,
                        pan: 0,
                    });
                    self.beds[i] = (v, gain);
                }
                Some(_) => {}
            }
        }
    }

    fn sfx_ceiling_scale(&self, sum: u32) -> u16 {
        let ceil = u32::from(self.cfg.sfx_gain_ceiling);
        if ceil == 0 || sum <= ceil {
            1000
        } else {
            ((ceil.saturating_mul(1000)) / sum).clamp(150, 1000) as u16
        }
    }

    /// Sends bus levels that changed: settings, mute, SFX ceiling ducking, and ambience ducking.
    /// `Bus::Music` and `Bus::Ambience` are strictly independent: changing `ambience` never alters
    /// `Bus::Music`, and changing `music` never alters `Bus::Ambience`.
    fn push_buses(&mut self) {
        let s = self.settings;
        let master = if s.muted {
            0
        } else {
            u16::from(s.master.min(100)) * 10
        };
        let music = u16::from(s.music.min(100)) * 10;
        let duck = self.duck.map_or(1000, |(l, _)| u32::from(l));
        let amb = (u32::from(s.ambience.min(100)) * 10 * duck / 1000) as u16;
        let sfx_scale = self.sfx_ceiling_scale(self.active_sfx_gain_sum());
        let sfx = (u32::from(s.sfx.min(100)) * 10 * u32::from(sfx_scale) / 1000) as u16;
        let ui = u16::from(s.ui.min(100)) * 10;
        let levels = [
            (Bus::Master, master),
            (Bus::Music, music),
            (Bus::Ambience, amb),
            (Bus::Sfx, sfx),
            (Bus::Ui, ui),
        ];
        for (i, (bus, level)) in levels.into_iter().enumerate() {
            if self.sent_bus[i] != Some(level) {
                self.sent_bus[i] = Some(level);
                self.out.push(AudioCommand::BusLevel { bus, level });
            }
        }
    }
}

fn loop_clip(composer: &Composer, profile: ProfileIx, role: ClipRole) -> Option<ClipStart> {
    let of_target = Selection {
        gesture: Gesture::Douse,
        target: Some(profile),
        agent: None,
    };
    let (clip, cdb) = composer.sounds.clip(of_target, role, 0)?;
    Some(ClipStart {
        clip: clip.to_owned(),
        delay_ms: 0,
        rate: 1000,
        gain: composer.sounds.gain(cdb),
        length_ms: None,
        fade_out_ms: 0,
    })
}

fn centroid(count: u64, x_sum: u64) -> Option<i32> {
    (count > 0).then(|| (x_sum / count).min(i32::MAX as u64) as i32)
}

/// Deterministic integer approximation of `1000 / sqrt(n)` for `n >= 1`, clamped to `1..=1000`.
fn inv_sqrt_milli(n: u64) -> u16 {
    if n <= 1 {
        return 1000;
    }
    let root = n.saturating_mul(1_000_000).isqrt().max(1);
    (1_000_000 / root).clamp(1, 1000) as u16
}
