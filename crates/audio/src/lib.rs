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

mod config;
pub mod synth;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sim::{Outcome, SimEvent, TeamId, TickStats, TurnPhase};

pub use config::{
    Ambience, ClassPlay, ClassRule, ConfigError, DirectorConfig, Duck, EventKey, EventRule, Music,
    Patch, Retreat, Space, Swell, db_to_milli,
};
use config::{CClass, Compiled, PatchIx, SLOTS};

/// Mix buses (UA §2.1). `Master` scales the other two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Bus {
    Master,
    /// Foley and combat.
    Sfx,
    /// Rain, drone, music and stings.
    Ambience,
}

/// A voice handle, unique for the director's lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VoiceId(pub u32);

/// Generative score states (UA §2.4). The backend owns the music itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MusicState {
    Silent,
    /// Title, lobby and settings: the Dorian drone and Rhodes swells.
    Menu,
    /// Editors (spellcraft, world canvas, pixel wardrobe).
    Crafting,
    /// The subdued bass pulse of an active match.
    Match,
    /// Match plus the climbing contrabass ostinato.
    SuddenDeath,
    Victory,
    Defeat,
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
    /// Viewport width; 0 disables panning.
    pub width: u16,
    /// Camera deep underground: the ambient bed muffles (UA §2.4).
    pub underground: bool,
}

/// Audio settings (UA §3.9 `tab.settings.audio`). Volumes are percent, `0..=100`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub master: u8,
    pub sfx: u8,
    pub ambience: u8,
    pub muted: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            master: 100,
            sfx: 100,
            ambience: 100,
            muted: false,
        }
    }
}

/// UI and match-lifecycle inputs that are not sim events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cue {
    /// A UI sound by patch name (`UiEffect::Sfx`).
    Ui(String),
    /// On a menu screen (title, lobby, settings).
    Menu,
    /// On an editor screen (spellcraft, world canvas, pixel wardrobe).
    Crafting,
    /// A match began. `local_team` picks victory or defeat music (`None`: hot-seat or
    /// spectator, any win is a victory); `retreat_ticks` is `MatchConfig::retreat`.
    MatchStarted {
        local_team: Option<TeamId>,
        retreat_ticks: u32,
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
    /// UI cues naming no patch.
    pub unknown_cue: u32,
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    patch: PatchIx,
    start: u64,
    end: u64,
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

/// Loop param updates smaller than these are not sent (rate limit), unless the target is reached.
const PARAM_GAIN_STEP: u16 = 10;
const PARAM_PAN_STEP: i16 = 20;
/// UA §2.1 pan clamp, per mille.
const PAN_MAX: i64 = 850;
/// Sudden-death transposition cap, semitones.
const SD_MAX_TRANSPOSE: u16 = 12;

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
    loops: [Option<LoopVoice>; SLOTS],
    acc: [ClassAcc; SLOTS],

    view: View,
    settings: Settings,
    sent_bus: [Option<u16>; 3],
    /// `(ambience gain per mille, until frame)`.
    duck: Option<(u16, u64)>,

    /// Started bed voices and their current gain.
    beds: Vec<(VoiceId, u16)>,
    music: (MusicState, u8),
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
}

impl AudioDirector {
    /// Builds a director. `class_names[i]` names `SfxClass` `i` (`Tables::sfx_classes`); the
    /// config refers to classes by name only, so audio edits never touch class order.
    pub fn new<S: AsRef<str>>(
        config: &DirectorConfig,
        class_names: &[S],
    ) -> Result<Self, ConfigError> {
        Ok(AudioDirector {
            cfg: config.compile(class_names)?,
            now: 0,
            next_voice: 0,
            out: Vec::new(),
            stats: DirectorStats::default(),
            voices: BTreeMap::new(),
            last_start: BTreeMap::new(),
            loops: [None; SLOTS],
            acc: [ClassAcc::default(); SLOTS],
            view: View::default(),
            settings: Settings::default(),
            sent_bus: [None; 3],
            duck: None,
            beds: Vec::new(),
            music: (MusicState::Silent, 0),
            local_team: None,
            retreat_ticks: 180,
            retreat: None,
            sudden_death_round: None,
            kos_this_turn: 0,
            music_loops: Vec::new(),
            swell_at: None,
            swell_seq: 0,
            streamed_music: false,
        })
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
        for e in events {
            self.event(e);
        }
        let slots = stats.classes.iter().chain(core::iter::once(&stats.hover));
        for (i, s) in slots.enumerate() {
            match self.cfg.classes[i] {
                Some(CClass::Loop { .. }) => {
                    let a = &mut self.acc[i];
                    a.count = a.count.saturating_add(u64::from(s.count));
                    a.x_sum = a.x_sum.saturating_add(s.x_sum);
                    a.ticks = a.ticks.saturating_add(1);
                }
                Some(CClass::Burst { patch, min_count }) if s.count >= min_count => {
                    let x = centroid(u64::from(s.count), s.x_sum);
                    self.trigger(patch, x, None);
                }
                _ => {}
            }
        }
        self.retreat_step();
    }

    pub fn cue(&mut self, cue: &Cue) {
        match cue {
            Cue::Ui(name) => match self.cfg.patch(name) {
                Some(ix) => self.trigger(ix, None, None),
                None => self.stats.unknown_cue += 1,
            },
            Cue::Menu => {
                self.end_retreat();
                self.sudden_death_round = None;
                self.set_music(MusicState::Menu, 0);
            }
            Cue::Crafting => {
                self.end_retreat();
                self.sudden_death_round = None;
                self.set_music(MusicState::Crafting, 0);
            }
            Cue::MatchStarted {
                local_team,
                retreat_ticks,
            } => {
                self.end_retreat();
                self.local_team = *local_team;
                self.retreat_ticks = *retreat_ticks;
                self.sudden_death_round = None;
                self.kos_this_turn = 0;
                self.set_music(MusicState::Match, 0);
            }
        }
    }

    /// Ends the frame: updates loops, the bed and ducking from what arrived since the last
    /// frame, then advances the clock and frees finished one-shot voices.
    pub fn frame(&mut self, view: View) {
        self.view = view;
        self.update_loops();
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
    }

    // -----------------------------------------------------------------------------------------

    fn event(&mut self, e: &SimEvent) {
        let mut variant = None;
        let (key, x) = match e {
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
            SimEvent::BodySpawned { at, .. } => (EventKey::BodySpawned, Some(at.x)),
            SimEvent::Impact { at, .. } => (EventKey::Impact, Some(at.x)),
            SimEvent::Explosion { at, .. } => (EventKey::Explosion, Some(at.x)),
            SimEvent::Damage { kind, at, .. } => (EventKey::Damage(*kind), Some(at.x)),
            SimEvent::StainChanged { .. } => (EventKey::StainChanged, None),
            SimEvent::StatusApplied { .. } => (EventKey::StatusApplied, None),
            SimEvent::Knockout { at, .. } => {
                self.kos_this_turn = self.kos_this_turn.saturating_add(1);
                if self.kos_this_turn >= 2 {
                    self.fire(EventKey::MultiKill, None);
                }
                (EventKey::Knockout, Some(at.x))
            }
            SimEvent::RingOut { at, .. } => (EventKey::RingOut, Some(at.x)),
            SimEvent::Footstep { mat, at, .. } => {
                variant = Some(mat.0);
                (EventKey::Footstep, Some(at.x))
            }
            SimEvent::Landed { mat, at, .. } => {
                variant = Some(mat.0);
                (EventKey::Landed, Some(at.x))
            }
            SimEvent::SuddenDeath { round } => {
                self.sudden_death_round = Some(*round);
                self.set_music(MusicState::SuddenDeath, 0);
                (EventKey::SuddenDeath, None)
            }
            SimEvent::MatchEnded { outcome } => {
                self.end_retreat();
                let won = match (outcome, self.local_team) {
                    (Outcome::Win(_), None) => true,
                    (Outcome::Win(t), Some(me)) => *t == me,
                    (Outcome::Draw, _) => false,
                };
                let state = if won {
                    MusicState::Victory
                } else {
                    MusicState::Defeat
                };
                self.set_music(state, 0);
                (EventKey::MatchEnded, None)
            }
        };
        self.fire_variant(key, x, variant);
    }

    /// Triggers every patch mapped to `key`, in authoring order.
    fn fire(&mut self, key: EventKey, x: Option<i32>) {
        self.fire_variant(key, x, None);
    }

    fn fire_variant(&mut self, key: EventKey, x: Option<i32>, variant: Option<u8>) {
        let mut i = self.cfg.events.partition_point(|&(k, _)| k < key);
        while let Some(&(k, patch)) = self.cfg.events.get(i) {
            if k != key {
                break;
            }
            self.trigger(patch, x, variant);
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
        if self.streamed_music {
            return;
        }
        self.sync_procedural_music(state, transpose, entering);
    }

    fn sync_procedural_music(&mut self, state: MusicState, transpose: u8, entering: bool) {
        let Some(m) = self.cfg.music.clone() else {
            return;
        };
        let want: &[PatchIx] = match state {
            MusicState::Menu => &m.menu,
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

    /// Distance attenuation of a sound at column `x`, per mille (`Space`). Unpositioned sounds
    /// (UI, stings, music) are never attenuated. Linear in amplitude between the dB endpoints.
    fn spatial(&self, x: Option<i32>) -> u16 {
        let Some(x) = x else { return 1000 };
        let sp = self.cfg.space;
        let w = i64::from(self.view.width);
        if w == 0 {
            return 1000;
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
        // On screen within w/2 of the centre; full roll-off at w.
        let d = (i64::from(x) - i64::from(self.view.x)).abs();
        let half = (w / 2).max(1);
        let off = if d <= half {
            1000
        } else if d >= w {
            i64::from(sp.offscreen_gain)
        } else {
            lerp(1000, i64::from(sp.offscreen_gain), d - half, w - half)
        };
        (zoom * off / 1000) as u16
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

    /// Starts a one-shot of `patch` at column `x`, applying mute, gap, caps and stealing.
    fn trigger(&mut self, patch: PatchIx, x: Option<i32>, variant: Option<u8>) {
        let now = self.now;
        if self.settings.muted {
            self.stats.dropped_muted += 1;
            return;
        }
        let p = &self.cfg.patches[usize::from(patch)];
        let (cap, priority, min_gap) = (p.max_voices, p.priority, p.min_gap);
        if let Some(&last) = self.last_start.get(&patch)
            && now < last + u64::from(min_gap)
        {
            self.stats.dropped_gap += 1;
            return;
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
                    return;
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
                    return;
                }
            }
        }
        let voice = self.alloc_voice();
        let p = &self.cfg.patches[usize::from(patch)];
        self.voices.insert(
            voice,
            Voice {
                patch,
                start: now,
                end: now + u64::from(p.len),
            },
        );
        let cmd = AudioCommand::Play {
            voice,
            patch: p.name.clone(),
            bus: p.bus,
            gain: (u32::from(p.gain) * u32::from(self.spatial(x)) / 1000) as u16,
            pan: self.pan(x),
            looping: false,
            variant,
            semitones: 0,
        };
        let duck = p.duck;
        self.out.push(cmd);
        self.last_start.insert(patch, now);
        self.stats.played += 1;
        if let Some((level, frames)) = duck {
            let until = now + u64::from(frames);
            self.duck = Some(match self.duck {
                Some((l, u)) => (l.min(level), u.max(until)),
                None => (level, until),
            });
            self.push_buses();
        }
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
            let avg = acc.count / u64::from(acc.ticks);
            let level = (avg.saturating_mul(1000) / u64::from(full)).min(1000);
            let x = centroid(acc.count, acc.x_sum);
            // An empty tick has no centroid: attenuate as last heard while fading.
            let at = x.or(self.loops[i].map(|l| l.x));
            let target = (level * u64::from(self.patch_gain(patch)) / 1000
                * u64::from(self.spatial(at))
                / 1000) as u16;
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
                        lv.gain.saturating_sub(release).max(target)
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

    /// Sends bus levels that changed: settings, mute and ambience ducking.
    fn push_buses(&mut self) {
        let s = self.settings;
        let master = if s.muted {
            0
        } else {
            u16::from(s.master.min(100)) * 10
        };
        let duck = self.duck.map_or(1000, |(l, _)| u32::from(l));
        let amb = (u32::from(s.ambience.min(100)) * 10 * duck / 1000) as u16;
        let levels = [
            (Bus::Master, master),
            (Bus::Sfx, u16::from(s.sfx.min(100)) * 10),
            (Bus::Ambience, amb),
        ];
        for (i, (bus, level)) in levels.into_iter().enumerate() {
            if self.sent_bus[i] != Some(level) {
                self.sent_bus[i] = Some(level);
                self.out.push(AudioCommand::BusLevel { bus, level });
            }
        }
    }
}

fn centroid(count: u64, x_sum: u64) -> Option<i32> {
    (count > 0).then(|| (x_sum / count).min(i32::MAX as u64) as i32)
}
