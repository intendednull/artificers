//! Bevy-free procedural audio synth (native-spec §3.2, UA Part II).
//!
//! Mirrors `crates/client/src/audio.js` in plain, safe Rust:
//! - executes the `content/audio.ron` patches (`Osc`, `Noise`, `Partials`, `Fm`, `Clicks`;
//!   biquad `Lowpass`/`Highpass`/`Bandpass` with sweeps; wave-shaper bitcrush and drive;
//!   sine AM; ADSR + reverse envelopes; per-material footstep retuning),
//! - fixed voice pool (`MAX_VOICES`), three smoothed buses (`Master`, `Sfx`, `Ambience`),
//!   a stereo feedback-delay cellar reverb (~0.45 s dark tail), and a soft-knee master limiter,
//! - lock-free, allocation-free, panic-free [`Synth::render`] and [`Synth::apply`],
//! - bounded lock-free SPSC [`command_queue`] with patch-name resolution on the main thread
//!   ([`PatchTable`]),
//! - clip voices ([`crate::clip_player`]) for the element sounds.

use std::f32::consts::FRAC_PI_2;
use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use content::present::{AudioPatches, Env, FilterKind, NoiseColor, Source, Sweep, Wave};

use crate::clip_player::{ClipEntry, ClipId, ClipPlayer, ClipStore};
use crate::{AudioCommand, Bus, ClipStart, VoiceId};

/// Maximum concurrent voices in the synth pool (director budget is 24 one-shots + ~10 loops +
/// releasing voices).
pub const MAX_VOICES: usize = 64;
/// Maximum layers supported per patch/voice.
const MAX_LAYERS: usize = 8;
/// Maximum partials supported per `Source::Partials` layer.
const MAX_PARTIALS: usize = 8;
/// Maximum control points supported per frequency `Sweep`.
const MAX_SWEEP_POINTS: usize = 8;
/// Default bounded command queue capacity (power of two).
pub const DEFAULT_QUEUE_CAPACITY: usize = 512;
/// Samples between biquad coefficient updates during a filter sweep (~3 kHz at 48 kHz).
const FILTER_UPDATE_STRIDE: u32 = 16;

// ------------------------------------------------------------------------------------- commands

/// Resolved patch index into the synth's compiled patch table (no `String` on the audio thread).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PatchId(pub u16);

/// Backend command with patch name resolved to [`PatchId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SynthCommand {
    Play {
        voice: VoiceId,
        patch: PatchId,
        bus: Bus,
        gain: u16,
        pan: i16,
        looping: bool,
        variant: Option<u8>,
        semitones: u8,
    },
    Param {
        voice: VoiceId,
        gain: u16,
        pan: i16,
    },
    Stop {
        voice: VoiceId,
    },
    BusLevel {
        bus: Bus,
        level: u16,
    },
    /// Starts a clip voice. If `restart` is false and the voice plays, the command only sets the
    /// gain and the pan. [`SynthCommand::AddClip`] adds the clips.
    StartClips {
        voice: VoiceId,
        bus: Bus,
        gain: u16,
        pan: i16,
        looping: bool,
        restart: bool,
    },
    AddClip {
        voice: VoiceId,
        entry: ClipEntry,
    },
}

impl SynthCommand {
    fn pack(self) -> (u64, u64) {
        match self {
            SynthCommand::Play {
                voice,
                patch,
                bus,
                gain,
                pan,
                looping,
                variant,
                semitones,
            } => {
                let mut w0: u64 = 0; // tag 0
                w0 |= (bus_to_u64(bus) & 0b111) << 3;
                w0 |= u64::from(looping) << 6;
                w0 |= u64::from(variant.is_some()) << 7;
                w0 |= u64::from(variant.unwrap_or(0)) << 8;
                w0 |= u64::from(semitones) << 16;
                w0 |= u64::from(voice.0) << 32;

                let mut w1: u64 = u64::from(patch.0);
                w1 |= u64::from(gain) << 16;
                w1 |= u64::from(pan as u16) << 32;
                (w0, w1)
            }
            SynthCommand::Param { voice, gain, pan } => {
                let w0: u64 = 1 | (u64::from(voice.0) << 32);
                let w1: u64 = (u64::from(gain) << 16) | (u64::from(pan as u16) << 32);
                (w0, w1)
            }
            SynthCommand::Stop { voice } => (2 | (u64::from(voice.0) << 32), 0),
            SynthCommand::BusLevel { bus, level } => {
                let w0: u64 = 3 | ((bus_to_u64(bus) & 0b111) << 3);
                let w1: u64 = u64::from(level) << 16;
                (w0, w1)
            }
            SynthCommand::StartClips {
                voice,
                bus,
                gain,
                pan,
                looping,
                restart,
            } => {
                let w0 = 4
                    | ((bus_to_u64(bus) & 0b111) << 3)
                    | (u64::from(looping) << 6)
                    | (u64::from(restart) << 7)
                    | (u64::from(voice.0) << 32);
                let w1 = (u64::from(gain) << 16) | (u64::from(pan as u16) << 32);
                (w0, w1)
            }
            SynthCommand::AddClip { voice, entry } => {
                let w0 = 5
                    | (u64::from(entry.clip.0) << 8)
                    | (u64::from(entry.delay_ms) << 16)
                    | (u64::from(voice.0) << 32);
                let w1 = u64::from(entry.rate)
                    | (u64::from(entry.gain) << 16)
                    | (u64::from(entry.length_ms) << 32)
                    | (u64::from(entry.fade_out_ms) << 48);
                (w0, w1)
            }
        }
    }

    fn unpack(w0: u64, w1: u64) -> Option<SynthCommand> {
        let tag = w0 & 0b111;
        let voice = VoiceId((w0 >> 32) as u32);
        match tag {
            0 => {
                let bus = u64_to_bus((w0 >> 3) & 0b111);
                let looping = ((w0 >> 6) & 1) != 0;
                let has_variant = ((w0 >> 7) & 1) != 0;
                let variant = has_variant.then_some(((w0 >> 8) & 0xFF) as u8);
                let semitones = ((w0 >> 16) & 0xFF) as u8;
                let patch = PatchId((w1 & 0xFFFF) as u16);
                let gain = ((w1 >> 16) & 0xFFFF) as u16;
                let pan = ((w1 >> 32) & 0xFFFF) as u16 as i16;
                Some(SynthCommand::Play {
                    voice,
                    patch,
                    bus,
                    gain,
                    pan,
                    looping,
                    variant,
                    semitones,
                })
            }
            1 => {
                let gain = ((w1 >> 16) & 0xFFFF) as u16;
                let pan = ((w1 >> 32) & 0xFFFF) as u16 as i16;
                Some(SynthCommand::Param { voice, gain, pan })
            }
            2 => Some(SynthCommand::Stop { voice }),
            3 => {
                let bus = u64_to_bus((w0 >> 3) & 0b111);
                let level = ((w1 >> 16) & 0xFFFF) as u16;
                Some(SynthCommand::BusLevel { bus, level })
            }
            4 => Some(SynthCommand::StartClips {
                voice,
                bus: u64_to_bus((w0 >> 3) & 0b111),
                gain: (w1 >> 16) as u16,
                pan: (w1 >> 32) as u16 as i16,
                looping: ((w0 >> 6) & 1) != 0,
                restart: ((w0 >> 7) & 1) != 0,
            }),
            5 => Some(SynthCommand::AddClip {
                voice,
                entry: ClipEntry {
                    clip: ClipId((w0 >> 8) as u8),
                    delay_ms: (w0 >> 16) as u16,
                    rate: w1 as u16,
                    gain: (w1 >> 16) as u16,
                    length_ms: (w1 >> 32) as u16,
                    fade_out_ms: (w1 >> 48) as u16,
                },
            }),
            _ => None,
        }
    }
}

fn bus_to_u64(bus: Bus) -> u64 {
    match bus {
        Bus::Master => 0,
        Bus::Music => 1,
        Bus::Ambience => 2,
        Bus::Sfx => 3,
        Bus::Ui => 4,
    }
}

fn u64_to_bus(v: u64) -> Bus {
    match v {
        0 => Bus::Master,
        1 => Bus::Music,
        2 => Bus::Ambience,
        4 => Bus::Ui,
        _ => Bus::Sfx,
    }
}

/// Main-thread lookup table translating patch names to [`PatchId`] so no strings cross to the
/// audio thread.
#[derive(Clone, Debug, Default)]
pub struct PatchTable {
    names: Vec<String>,
    clips: Vec<String>,
}

impl PatchTable {
    pub fn from_patches(patches: &AudioPatches) -> Self {
        Self {
            names: patches
                .patches
                .iter()
                .take(usize::from(u16::MAX))
                .map(|p| p.name.clone())
                .collect(),
            clips: Vec::new(),
        }
    }

    /// Sets the clip names. The index of a name is the index of the clip in the
    /// [`crate::clip_player::ClipBank`]. The table uses the first 256 names.
    pub fn with_clips(mut self, names: &[&str]) -> Self {
        self.clips = names.iter().take(256).map(|n| (*n).into()).collect();
        self
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn resolve(&self, name: &str) -> Option<PatchId> {
        self.names
            .iter()
            .position(|n| n == name)
            .map(|i| PatchId(i as u16))
    }

    /// Gives each [`SynthCommand`] of an [`AudioCommand`] to `emit`. A clip command becomes one
    /// command for the voice and one command for each known clip.
    pub fn translate_each(&self, cmd: &AudioCommand, mut emit: impl FnMut(SynthCommand)) {
        let (voice, bus, gain, pan, looping, restart, clips) = match cmd {
            AudioCommand::PlayClips {
                voice,
                bus,
                gain,
                pan,
                looping,
                clips,
            } => (*voice, *bus, *gain, *pan, *looping, true, clips),
            AudioCommand::AddClips {
                voice,
                bus,
                gain,
                pan,
                clips,
            } => (*voice, *bus, *gain, *pan, false, false, clips),
            _ => return self.translate(cmd).into_iter().for_each(emit),
        };
        emit(SynthCommand::StartClips {
            voice,
            bus,
            gain,
            pan,
            looping,
            restart,
        });
        for entry in clips.iter().filter_map(|c| self.clip_entry(c)) {
            emit(SynthCommand::AddClip { voice, entry });
        }
    }

    fn clip_entry(&self, c: &ClipStart) -> Option<ClipEntry> {
        let index = self.clips.iter().position(|n| *n == c.clip)?;
        Some(ClipEntry {
            clip: ClipId(index as u8),
            delay_ms: c.delay_ms,
            rate: c.rate,
            gain: c.gain,
            length_ms: c.length_ms.map_or(0, |ms| ms.max(1)),
            fade_out_ms: c.fade_out_ms,
        })
    }

    /// Converts an [`AudioCommand`] into a [`SynthCommand`]. Returns `None` for
    /// the clip commands (use [`PatchTable::translate_each`]), the music commands ([`AudioCommand::Music`], [`AudioCommand::MusicMap`],
    /// [`AudioCommand::MusicIntensity`]) or unknown patch names.
    pub fn translate(&self, cmd: &AudioCommand) -> Option<SynthCommand> {
        match cmd {
            AudioCommand::Play {
                voice,
                patch,
                bus,
                gain,
                pan,
                looping,
                variant,
                semitones,
            } => Some(SynthCommand::Play {
                voice: *voice,
                patch: self.resolve(patch)?,
                bus: *bus,
                gain: *gain,
                pan: *pan,
                looping: *looping,
                variant: *variant,
                semitones: *semitones,
            }),
            AudioCommand::Param { voice, gain, pan } => Some(SynthCommand::Param {
                voice: *voice,
                gain: *gain,
                pan: *pan,
            }),
            AudioCommand::Stop { voice } => Some(SynthCommand::Stop { voice: *voice }),
            AudioCommand::BusLevel { bus, level } => Some(SynthCommand::BusLevel {
                bus: *bus,
                level: *level,
            }),
            AudioCommand::PlayClips { .. } | AudioCommand::AddClips { .. } => None,
            AudioCommand::Music { .. }
            | AudioCommand::MusicMap { .. }
            | AudioCommand::MusicIntensity { .. } => None,
        }
    }
}

// ----------------------------------------------------------------------------- bounded SPSC queue

struct RingInner {
    slots: Box<[[AtomicU64; 2]]>,
    mask: usize,
    head: AtomicUsize,
    tail: AtomicUsize,
    dropped: AtomicU64,
}

/// Producer end of the bounded lock-free SPSC [`SynthCommand`] queue (main thread).
pub struct CommandSender {
    inner: Arc<RingInner>,
}

/// Consumer end of the bounded lock-free SPSC [`SynthCommand`] queue (audio thread).
pub struct CommandReceiver {
    inner: Arc<RingInner>,
}

/// Creates a bounded, wait-free, allocation-free SPSC queue for crossing from the main thread to
/// the audio thread. `capacity` is rounded up to a power of two (minimum 16).
pub fn command_queue(capacity: usize) -> (CommandSender, CommandReceiver) {
    let cap = capacity.max(16).next_power_of_two();
    let mut slots = Vec::with_capacity(cap);
    for _ in 0..cap {
        slots.push([AtomicU64::new(0), AtomicU64::new(0)]);
    }
    let inner = Arc::new(RingInner {
        slots: slots.into_boxed_slice(),
        mask: cap - 1,
        head: AtomicUsize::new(0),
        tail: AtomicUsize::new(0),
        dropped: AtomicU64::new(0),
    });
    (
        CommandSender {
            inner: Arc::clone(&inner),
        },
        CommandReceiver { inner },
    )
}

impl CommandSender {
    /// Pushes `cmd` into the queue. If full, drops the command, increments [`Self::dropped`] and
    /// returns `false`. Never blocks or allocates.
    pub fn push(&mut self, cmd: SynthCommand) -> bool {
        let cap = self.inner.slots.len();
        let tail = self.inner.tail.load(Ordering::Relaxed);
        let head = self.inner.head.load(Ordering::Acquire);
        if tail.wrapping_sub(head) >= cap {
            self.inner.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let (w0, w1) = cmd.pack();
        let slot = &self.inner.slots[tail & self.inner.mask];
        slot[0].store(w0, Ordering::Relaxed);
        slot[1].store(w1, Ordering::Relaxed);
        self.inner
            .tail
            .store(tail.wrapping_add(1), Ordering::Release);
        true
    }

    pub fn dropped(&self) -> u64 {
        self.inner.dropped.load(Ordering::Relaxed)
    }

    pub fn capacity(&self) -> usize {
        self.inner.slots.len()
    }
}

impl CommandReceiver {
    /// Pops the next queued command, if any. Never blocks, locks, allocates, or panics.
    pub fn pop(&mut self) -> Option<SynthCommand> {
        let head = self.inner.head.load(Ordering::Relaxed);
        let tail = self.inner.tail.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let slot = &self.inner.slots[head & self.inner.mask];
        let w0 = slot[0].load(Ordering::Relaxed);
        let w1 = slot[1].load(Ordering::Relaxed);
        self.inner
            .head
            .store(head.wrapping_add(1), Ordering::Release);
        SynthCommand::unpack(w0, w1)
    }

    pub fn dropped(&self) -> u64 {
        self.inner.dropped.load(Ordering::Relaxed)
    }
}

// ----------------------------------------------------------------------------- compiled patch IR

#[derive(Clone, Copy)]
struct CSweep {
    points: [f32; MAX_SWEEP_POINTS],
    len: u8,
    ms: u16,
}

impl Default for CSweep {
    fn default() -> Self {
        Self {
            points: [440.0; MAX_SWEEP_POINTS],
            len: 1,
            ms: 0,
        }
    }
}

impl CSweep {
    fn from_sweep(s: &Sweep) -> Self {
        let mut out = Self::default();
        if s.points.is_empty() {
            return out;
        }
        let n = s.points.len().min(MAX_SWEEP_POINTS);
        for (i, &pt) in s.points.iter().take(n).enumerate() {
            out.points[i] = if pt.is_finite() && pt > 0.0 {
                pt
            } else {
                440.0
            };
        }
        out.len = n as u8;
        out.ms = s.ms;
        out
    }

    /// Evaluates the exponential sweep at `t_sec`, scaled by `mul`, matching `audio.js`.
    #[inline]
    fn eval(&self, t_sec: f32, mul: f32) -> f32 {
        let n = usize::from(self.len);
        if n <= 1 || self.ms == 0 {
            return (self.points[0] * mul).max(1.0);
        }
        let segs = (n - 1) as f32;
        let total = f32::from(self.ms) * 0.001;
        if t_sec <= 0.0 {
            return (self.points[0] * mul).max(1.0);
        }
        if t_sec >= total {
            return (self.points[n - 1] * mul).max(1.0);
        }
        let pos = (t_sec / total) * segs;
        let idx = (pos as usize).min(n - 2);
        let frac = pos - idx as f32;
        let p0 = (self.points[idx] * mul).max(1.0);
        let p1 = (self.points[idx + 1] * mul).max(1.0);
        p0 * (p1 / p0).powf(frac)
    }

    #[inline]
    fn is_constant(&self) -> bool {
        self.len <= 1 || self.ms == 0
    }
}

#[derive(Clone, Copy)]
enum CSource {
    Osc { wave: Wave, hz: CSweep },
    Noise(NoiseColor),
    Partials { hz: [f32; MAX_PARTIALS], len: u8 },
    Fm { hz: CSweep, ratio: f32, index: f32 },
    Clicks { buf_idx: u16 },
}

#[derive(Clone, Copy)]
struct CFilter {
    kind: FilterKind,
    hz: CSweep,
    q: f32,
}

#[derive(Clone, Copy)]
struct CEnv {
    attack_s: f32,
    decay_s: f32,
    sustain: f32,
    release_s: f32,
    reverse: bool,
}

impl CEnv {
    fn from_env(e: &Env) -> Self {
        Self {
            attack_s: f32::from(e.attack_ms) * 0.001,
            decay_s: f32::from(e.decay_ms) * 0.001,
            sustain: if e.sustain.is_finite() {
                e.sustain.clamp(0.0, 1.0)
            } else {
                0.0
            },
            release_s: f32::from(e.release_ms) * 0.001,
            reverse: e.reverse,
        }
    }
}

#[derive(Clone, Copy)]
struct CLayer {
    source: CSource,
    filter: Option<CFilter>,
    env: CEnv,
    gain: f32,
    delay_samples: u32,
    am_hz: f32,
    crush_q: f32,
    drive_k: f32,
    drive_inv_tanh: f32,
}

#[derive(Clone)]
struct CPatch {
    layers: [Option<CLayer>; MAX_LAYERS],
    layer_count: u8,
    looped: bool,
    reverb_send: f32,
    release_s: f32,
    length_s: f32,
}

// ----------------------------------------------------------------------------- DSP building blocks

/// Deterministic xorshift64* PRNG for buffer generation and noise phase offsets.
#[derive(Clone, Copy)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform float in `[0, 1)`.
    #[inline]
    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / ((1u64 << 24) as f32))
    }

    /// Uniform float in `[-1, 1)`.
    #[inline]
    fn next_bipolar(&mut self) -> f32 {
        self.next_f32() * 2.0 - 1.0
    }
}

#[inline]
fn db_to_gain(db: f32) -> f32 {
    if !db.is_finite() {
        return 0.0;
    }
    10.0_f32.powf(db / 20.0)
}

#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn set_params(&mut self, kind: FilterKind, hz: f32, q: f32, sample_rate: f64) {
        let clamped_hz = f64::from(hz).clamp(20.0, 0.45 * sample_rate);
        let w0 = TAU * clamped_hz / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let q_f = if q.is_finite() { f64::from(q) } else { 0.707 };

        let (b0, b1, b2, a0, a1, a2) = match kind {
            FilterKind::Lowpass => {
                // Match WebAudio BiquadFilterNode: Q is in dB for lowpass/highpass.
                let q_lin = 10.0_f64.powf(q_f.clamp(-24.0, 24.0) / 20.0);
                let alpha = sin_w0 / (2.0 * q_lin);
                let b0 = (1.0 - cos_w0) * 0.5;
                (
                    b0,
                    1.0 - cos_w0,
                    b0,
                    1.0 + alpha,
                    -2.0 * cos_w0,
                    1.0 - alpha,
                )
            }
            FilterKind::Highpass => {
                let q_lin = 10.0_f64.powf(q_f.clamp(-24.0, 24.0) / 20.0);
                let alpha = sin_w0 / (2.0 * q_lin);
                let b0 = (1.0 + cos_w0) * 0.5;
                (
                    b0,
                    -(1.0 + cos_w0),
                    b0,
                    1.0 + alpha,
                    -2.0 * cos_w0,
                    1.0 - alpha,
                )
            }
            FilterKind::Bandpass => {
                let q_lin = q_f.clamp(0.05, 50.0);
                let alpha = sin_w0 / (2.0 * q_lin);
                (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
            }
        };
        let inv_a0 = 1.0 / a0;
        self.b0 = b0 * inv_a0;
        self.b1 = b1 * inv_a0;
        self.b2 = b2 * inv_a0;
        self.a1 = a1 * inv_a0;
        self.a2 = a2 * inv_a0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let x64 = f64::from(x);
        let y = self.b0 * x64 + self.z1;
        let z1 = self.b1 * x64 - self.a1 * y + self.z2;
        let z2 = self.b2 * x64 - self.a2 * y;
        self.z1 = if z1.abs() < 1e-20 { 0.0 } else { z1 };
        self.z2 = if z2.abs() < 1e-20 { 0.0 } else { z2 };
        y as f32
    }
}

// ----------------------------------------------------------------------------- reverb & limiter

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    filter_store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
            filter_store: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.idx];
        self.filter_store = out * (1.0 - damp) + self.filter_store * damp;
        if self.filter_store.abs() < 1e-12 {
            self.filter_store = 0.0;
        }
        let next = input + self.filter_store * feedback;
        self.buf[self.idx] = if next.abs() < 1e-12 { 0.0 } else { next };
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let out = -input + buf_out;
        let next = input + buf_out * 0.5;
        self.buf[self.idx] = if next.abs() < 1e-12 { 0.0 } else { next };
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

/// Stereo Schroeder/Freeverb-style cellar reverb (~0.45 s dark stone-cellar tail).
struct CellarReverb {
    combs_l: [Comb; 4],
    combs_r: [Comb; 4],
    allpass_l: [Allpass; 2],
    allpass_r: [Allpass; 2],
    feedback: f32,
    damp: f32,
    wet_gain: f32,
}

impl CellarReverb {
    fn new(sample_rate: u32) -> Self {
        let scale = f64::from(sample_rate) / 44_100.0;
        let s = |n: usize| ((n as f64 * scale).round() as usize).max(1);
        let spread = s(23);
        let comb_base = [1117, 1277, 1423, 1559];
        let ap_base = [227, 349];
        Self {
            combs_l: [
                Comb::new(s(comb_base[0])),
                Comb::new(s(comb_base[1])),
                Comb::new(s(comb_base[2])),
                Comb::new(s(comb_base[3])),
            ],
            combs_r: [
                Comb::new(s(comb_base[0]) + spread),
                Comb::new(s(comb_base[1]) + spread),
                Comb::new(s(comb_base[2]) + spread),
                Comb::new(s(comb_base[3]) + spread),
            ],
            allpass_l: [Allpass::new(s(ap_base[0])), Allpass::new(s(ap_base[1]))],
            allpass_r: [
                Allpass::new(s(ap_base[0]) + spread / 2),
                Allpass::new(s(ap_base[1]) + spread / 2),
            ],
            // ~0.45 s dark cellar tail (matches audio.js cellarImpulse decay).
            feedback: 0.74,
            damp: 0.55,
            wet_gain: 0.22,
        }
    }

    #[inline]
    fn process(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let mono_l = in_l * 0.7 + in_r * 0.3;
        let mono_r = in_r * 0.7 + in_l * 0.3;
        let mut l = 0.0;
        let mut r = 0.0;
        for c in &mut self.combs_l {
            l += c.process(mono_l, self.feedback, self.damp);
        }
        for c in &mut self.combs_r {
            r += c.process(mono_r, self.feedback, self.damp);
        }
        for ap in &mut self.allpass_l {
            l = ap.process(l);
        }
        for ap in &mut self.allpass_r {
            r = ap.process(r);
        }
        (l * self.wet_gain, r * self.wet_gain)
    }
}

/// Stereo-linked soft-knee compressor/limiter matching `audio.js` plus hard full-scale safety
/// ceiling (`soft_ceil`). Used on both the SFX bus (-10 dB, 16:1) and Master (-6 dB, 12:1).
struct BusLimiter {
    env: f32,
    attack_coeff: f32,
    release_coeff: f32,
    thresh_db: f32,
    knee_db: f32,
    ratio: f32,
}

impl BusLimiter {
    fn new(
        sample_rate: u32,
        thresh_db: f32,
        knee_db: f32,
        ratio: f32,
        attack_s: f32,
        release_s: f32,
    ) -> Self {
        let sr = sample_rate as f32;
        Self {
            env: 0.0,
            attack_coeff: 1.0 - (-1.0 / (attack_s * sr)).exp(),
            release_coeff: 1.0 - (-1.0 / (release_s * sr)).exp(),
            thresh_db,
            knee_db,
            ratio,
        }
    }

    fn master(sample_rate: u32) -> Self {
        Self::new(sample_rate, -6.0, 6.0, 12.0, 0.003, 0.150)
    }

    fn sfx(sample_rate: u32) -> Self {
        Self::new(sample_rate, -10.0, 6.0, 16.0, 0.002, 0.120)
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let l = if l.is_finite() { l } else { 0.0 };
        let r = if r.is_finite() { r } else { 0.0 };
        let peak = l.abs().max(r.abs());
        let coeff = if peak > self.env {
            self.attack_coeff
        } else {
            self.release_coeff
        };
        self.env += coeff * (peak - self.env);
        if self.env < 1e-12 {
            self.env = 0.0;
        }

        let gain = if self.env > 1e-6 {
            let db = 20.0 * self.env.log10();
            let over = db - self.thresh_db;
            let gr_db = if over <= -self.knee_db * 0.5 {
                0.0
            } else if over < self.knee_db * 0.5 {
                let x = over + self.knee_db * 0.5;
                (1.0 / self.ratio - 1.0) * x * x / (2.0 * self.knee_db)
            } else {
                (1.0 / self.ratio - 1.0) * over
            };
            10.0_f32.powf(gr_db / 20.0)
        } else {
            1.0
        };

        let ol = soft_ceil(l * gain);
        let or = soft_ceil(r * gain);
        (ol, or)
    }
}

/// Transparent soft ceiling above 0.95 so peaks never exceed ±1.0.
#[inline]
fn soft_ceil(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let ax = x.abs();
    if ax <= 0.95 {
        x
    } else {
        let excess = (ax - 0.95) / 0.05;
        let limited = 0.95 + 0.05 * excess.tanh();
        limited.min(1.0).copysign(x)
    }
}

// ----------------------------------------------------------------------------- runtime voice state

#[derive(Clone, Copy, Default)]
struct LayerState {
    sample: u32,
    phase: f64,
    mod_phase: f64,
    partials_phase: [f64; MAX_PARTIALS],
    noise_pos: f64,
    am_phase: f64,
    filter: Biquad,
    filter_countdown: u32,
    tone_hz: f32,
    tone_gain: f32,
    has_tone: bool,
    done: bool,
}

#[derive(Clone, Copy)]
struct VoiceSlot {
    active: bool,
    id: VoiceId,
    seq: u64,
    patch: u16,
    bus: Bus,
    looping: bool,
    mul: f32,
    gain: f32,
    target_gain: f32,
    pan: f32,
    target_pan: f32,
    releasing: bool,
    release_pos: u32,
    release_total: u32,
    release_start_gain: f32,
    elapsed: u32,
    max_samples: u32,
    layers: [LayerState; MAX_LAYERS],
}

impl Default for VoiceSlot {
    fn default() -> Self {
        Self {
            active: false,
            id: VoiceId(0),
            seq: 0,
            patch: 0,
            bus: Bus::Sfx,
            looping: false,
            mul: 1.0,
            gain: 0.0,
            target_gain: 0.0,
            pan: 0.0,
            target_pan: 0.0,
            releasing: false,
            release_pos: 0,
            release_total: 1,
            release_start_gain: 0.0,
            elapsed: 0,
            max_samples: 0,
            layers: [LayerState::default(); MAX_LAYERS],
        }
    }
}

// ----------------------------------------------------------------------------- Synth

/// Bevy-free procedural audio synthesizer executing `content/audio.ron` patches.
pub struct Synth {
    sample_rate: u32,
    inv_sr: f32,
    inv_sr_f64: f64,
    patches: Vec<CPatch>,
    tones: Vec<(f32, f32)>,
    noise_white: Vec<f32>,
    noise_pink: Vec<f32>,
    noise_brown: Vec<f32>,
    click_buffers: Vec<Vec<f32>>,
    voices: Box<[VoiceSlot; MAX_VOICES]>,
    next_seq: u64,
    rng: Rng,
    bus_level: [f32; 5],
    bus_target: [f32; 5],
    bus_smooth: f32,
    param_smooth: f32,
    reverb: CellarReverb,
    sfx_limiter: BusLimiter,
    limiter: BusLimiter,
    clips: ClipPlayer,
}

impl Synth {
    /// Builds a synth for `patches` and per-material footstep `tones` at `sample_rate` Hz.
    /// All buffers (noise, click loops, reverb delay lines, voice pool) are allocated once here.
    pub fn new(patches: &AudioPatches, tones: &[(f32, f32)], sample_rate: u32) -> Synth {
        let sr = sample_rate.clamp(8_000, 192_000);
        let mut rng = Rng::new(0x5255_4E45_4252_454B); // "RUNEBREK"
        let noise_white = build_noise_buffer(NoiseColor::White, sr, &mut rng);
        let noise_pink = build_noise_buffer(NoiseColor::Pink, sr, &mut rng);
        let noise_brown = build_noise_buffer(NoiseColor::Brown, sr, &mut rng);

        let mut click_keys: Vec<(u32, u32)> = Vec::new();
        let mut click_buffers: Vec<Vec<f32>> = Vec::new();
        let mut compiled = Vec::with_capacity(patches.patches.len());

        for p in patches.patches.iter().take(usize::from(u16::MAX)) {
            let mut layers = [None; MAX_LAYERS];
            let mut layer_count = 0u8;
            let mut release_s = 0.03f32;
            let mut length_s = 0.0f32;

            for l in p.layers.iter().take(MAX_LAYERS) {
                let source = match &l.source {
                    Source::Osc { wave, hz } => CSource::Osc {
                        wave: *wave,
                        hz: CSweep::from_sweep(hz),
                    },
                    Source::Noise(c) => CSource::Noise(*c),
                    Source::Partials(pts) => {
                        let mut arr = [440.0; MAX_PARTIALS];
                        let n = pts.len().min(MAX_PARTIALS);
                        for (i, &hz) in pts.iter().take(n).enumerate() {
                            arr[i] = if hz.is_finite() && hz > 0.0 {
                                hz
                            } else {
                                440.0
                            };
                        }
                        CSource::Partials {
                            hz: arr,
                            len: n as u8,
                        }
                    }
                    Source::Fm { hz, ratio, index } => CSource::Fm {
                        hz: CSweep::from_sweep(hz),
                        ratio: if ratio.is_finite() { *ratio } else { 1.0 },
                        index: if index.is_finite() { *index } else { 0.0 },
                    },
                    Source::Clicks { rate } => {
                        let key = (rate.0.to_bits(), rate.1.to_bits());
                        let buf_idx = match click_keys.iter().position(|&k| k == key) {
                            Some(i) => i as u16,
                            None => {
                                let idx = click_buffers.len() as u16;
                                click_keys.push(key);
                                click_buffers
                                    .push(build_click_buffer(rate.0, rate.1, sr, &mut rng));
                                idx
                            }
                        };
                        CSource::Clicks { buf_idx }
                    }
                };

                let filter = l.filter.as_ref().map(|f| CFilter {
                    kind: f.kind,
                    hz: CSweep::from_sweep(&f.hz),
                    q: f.q,
                });
                let env = CEnv::from_env(&l.env);
                release_s = release_s.max(env.release_s);
                let l_len = f32::from(l.delay_ms) * 0.001
                    + env.attack_s
                    + env.decay_s
                    + env.release_s
                    + if env.reverse { 0.01 } else { 0.0 };
                length_s = length_s.max(l_len);

                let crush_q = l
                    .crush_bits
                    .filter(|&b| b > 0 && b <= 24)
                    .map_or(0.0, |b| (1u32 << (b - 1)) as f32);
                let drive_k = if l.drive_pct > 0 {
                    1.0 + f32::from(l.drive_pct) / 10.0
                } else {
                    0.0
                };
                let drive_inv_tanh = if drive_k > 0.0 {
                    1.0 / drive_k.tanh()
                } else {
                    1.0
                };

                layers[usize::from(layer_count)] = Some(CLayer {
                    source,
                    filter,
                    env,
                    gain: db_to_gain(l.gain_db),
                    delay_samples: (f32::from(l.delay_ms) * 0.001 * sr as f32).round() as u32,
                    am_hz: l.am_hz.filter(|&h| h.is_finite() && h > 0.0).unwrap_or(0.0),
                    crush_q,
                    drive_k,
                    drive_inv_tanh,
                });
                layer_count += 1;
            }

            compiled.push(CPatch {
                layers,
                layer_count,
                looped: p.looped,
                reverb_send: f32::from(p.reverb_pct.min(100)) * 0.01,
                release_s,
                length_s: length_s.max(0.02),
            });
        }

        let sr_f = sr as f32;
        let param_smooth = 1.0 - (-1.0 / (0.03 * sr_f)).exp();
        Synth {
            sample_rate: sr,
            inv_sr: 1.0 / sr_f,
            inv_sr_f64: 1.0 / f64::from(sr),
            patches: compiled,
            tones: tones.to_vec(),
            noise_white,
            noise_pink,
            noise_brown,
            click_buffers,
            voices: Box::new([VoiceSlot::default(); MAX_VOICES]),
            next_seq: 0,
            rng: Rng::new(0xA1C4_E317_9B2D_6F01),
            bus_level: [1.0; 5],
            bus_target: [1.0; 5],
            bus_smooth: 1.0 - (-1.0 / (0.02 * sr_f)).exp(),
            param_smooth,
            reverb: CellarReverb::new(sr),
            sfx_limiter: BusLimiter::sfx(sr),
            limiter: BusLimiter::master(sr),
            clips: ClipPlayer::new(sr, param_smooth),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Number of currently active (including releasing) voice slots.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count() + self.clips.active_voices()
    }

    /// The store for the decoded clips. Clip commands have no effect before a thread sets it.
    pub fn clip_store(&self) -> ClipStore {
        self.clips.store()
    }

    /// Applies one resolved command. Never allocates, locks, or panics.
    pub fn apply(&mut self, cmd: &SynthCommand) {
        match *cmd {
            SynthCommand::Play {
                voice,
                patch,
                bus,
                gain,
                pan,
                looping,
                variant,
                semitones,
            } => {
                let patch_idx = usize::from(patch.0);
                let Some(p) = self.patches.get(patch_idx) else {
                    return;
                };
                let slot_idx = self.alloc_slot(voice);
                let eff_looping = p.looped || looping;
                let mul = 2.0_f32.powf(f32::from(semitones) / 12.0);
                let g = f32::from(gain) * 0.001;
                let pan_f = (f32::from(pan) * 0.001).clamp(-1.0, 1.0);
                let tone = variant.and_then(|v| self.tones.get(usize::from(v)).copied());
                let max_samples = if eff_looping {
                    u32::MAX
                } else {
                    ((p.length_s + 0.05) * self.sample_rate as f32).ceil() as u32
                };

                self.next_seq = self.next_seq.wrapping_add(1);
                let seq = self.next_seq;
                let sr_f64 = f64::from(self.sample_rate);
                let mut layer_states = [LayerState::default(); MAX_LAYERS];

                for (slot, maybe_l) in layer_states
                    .iter_mut()
                    .zip(p.layers.iter())
                    .take(usize::from(p.layer_count))
                {
                    let Some(l) = *maybe_l else {
                        continue;
                    };
                    let mut ls = LayerState::default();
                    if let Some((hz, tg)) = tone {
                        ls.has_tone = true;
                        ls.tone_hz = hz.max(20.0);
                        ls.tone_gain = tg.max(0.0);
                    } else {
                        ls.tone_gain = 1.0;
                    }
                    if matches!(l.source, CSource::Noise(_) | CSource::Clicks { .. }) {
                        ls.noise_pos = f64::from(self.rng.next_f32()) * 1.5 * sr_f64;
                    }
                    if let Some(f) = l.filter {
                        let init_hz = if ls.has_tone {
                            ls.tone_hz
                        } else {
                            f.hz.eval(0.0, 1.0)
                        };
                        ls.filter.set_params(f.kind, init_hz, f.q, sr_f64);
                    }
                    *slot = ls;
                }

                self.voices[slot_idx] = VoiceSlot {
                    active: true,
                    id: voice,
                    seq,
                    patch: patch.0,
                    bus,
                    looping: eff_looping,
                    mul,
                    gain: g,
                    target_gain: g,
                    pan: pan_f,
                    target_pan: pan_f,
                    releasing: false,
                    release_pos: 0,
                    release_total: 1,
                    release_start_gain: g,
                    elapsed: 0,
                    max_samples,
                    layers: layer_states,
                };
            }
            SynthCommand::StartClips {
                voice,
                bus,
                gain,
                pan,
                looping,
                restart,
            } => self.clips.start(voice, bus, gain, pan, looping, restart),
            SynthCommand::AddClip { voice, entry } => self.clips.add(voice, entry),
            SynthCommand::Param { voice, gain, pan } => {
                self.clips.set(voice, gain, pan);
                for v in self.voices.iter_mut() {
                    if v.active && !v.releasing && v.id == voice {
                        v.target_gain = f32::from(gain) * 0.001;
                        v.target_pan = (f32::from(pan) * 0.001).clamp(-1.0, 1.0);
                        break;
                    }
                }
            }
            SynthCommand::Stop { voice } => {
                self.clips.stop(voice);
                for v in self.voices.iter_mut() {
                    if v.active && !v.releasing && v.id == voice {
                        let release_s = if v.looping {
                            let base = self
                                .patches
                                .get(usize::from(v.patch))
                                .map_or(0.1, |p| p.release_s);
                            if v.bus == Bus::Sfx {
                                base.min(0.15)
                            } else {
                                base
                            }
                        } else {
                            0.03
                        };
                        v.releasing = true;
                        v.release_pos = 0;
                        v.release_total =
                            (release_s * self.sample_rate as f32).round().max(1.0) as u32;
                        v.release_start_gain = v.gain;
                        break;
                    }
                }
            }
            SynthCommand::BusLevel { bus, level } => {
                let ix = bus_index(bus);
                self.bus_target[ix] = f32::from(level) * 0.001;
            }
        }
    }

    fn alloc_slot(&self, id: VoiceId) -> usize {
        // Reuse exact id if still present.
        if let Some(i) = self.voices.iter().position(|v| v.active && v.id == id) {
            return i;
        }
        // Free slot.
        if let Some(i) = self.voices.iter().position(|v| !v.active) {
            return i;
        }
        // Steal oldest releasing voice first, else oldest voice overall.
        self.voices
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| (!v.releasing, v.seq))
            .map_or(0, |(i, _)| i)
    }

    /// Renders interleaved stereo samples into `out` (`[L0, R0, L1, R1, ...]`).
    /// Never allocates, locks, or panics; all output samples are finite and within `[-1.0, 1.0]`.
    pub fn render(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        for f in 0..frames {
            // Smooth bus levels.
            for b in 0..5 {
                self.bus_level[b] += self.bus_smooth * (self.bus_target[b] - self.bus_level[b]);
            }

            let mut music_l = 0.0f32;
            let mut music_r = 0.0f32;
            let mut music_rev_l = 0.0f32;
            let mut music_rev_r = 0.0f32;
            let mut amb_l = 0.0f32;
            let mut amb_r = 0.0f32;
            let mut amb_rev_l = 0.0f32;
            let mut amb_rev_r = 0.0f32;
            let mut sfx_l = 0.0f32;
            let mut sfx_r = 0.0f32;
            let mut sfx_rev_l = 0.0f32;
            let mut sfx_rev_r = 0.0f32;
            let mut ui_l = 0.0f32;
            let mut ui_r = 0.0f32;
            let mut ui_rev_l = 0.0f32;
            let mut ui_rev_r = 0.0f32;
            let mut master_dry_l = 0.0f32;
            let mut master_dry_r = 0.0f32;

            for vi in 0..MAX_VOICES {
                if !self.voices[vi].active {
                    continue;
                }
                let patch_idx = usize::from(self.voices[vi].patch);
                let Some(patch) = self.patches.get(patch_idx) else {
                    self.voices[vi].active = false;
                    continue;
                };

                let v = &mut self.voices[vi];
                if v.releasing {
                    v.release_pos = v.release_pos.saturating_add(1);
                    if v.release_pos >= v.release_total {
                        v.active = false;
                        continue;
                    }
                    let frac = 1.0 - (v.release_pos as f32 / v.release_total as f32);
                    v.gain = v.release_start_gain * frac;
                } else {
                    v.gain += self.param_smooth * (v.target_gain - v.gain);
                    v.pan += self.param_smooth * (v.target_pan - v.pan);
                }

                let mut mono = 0.0f32;
                let mut any_alive = false;
                let layer_count = usize::from(patch.layer_count);

                for li in 0..layer_count {
                    let Some(layer) = patch.layers[li] else {
                        continue;
                    };
                    let ls = &mut v.layers[li];
                    if ls.done {
                        continue;
                    }
                    if v.elapsed < layer.delay_samples {
                        any_alive = true;
                        continue;
                    }

                    let t_sec = ls.sample as f32 * self.inv_sr;
                    let env_val = eval_env(&layer.env, t_sec, v.looping);
                    if env_val.is_none() {
                        ls.done = true;
                        continue;
                    }
                    any_alive = true;
                    let env_gain = env_val.unwrap_or(0.0);

                    let mut sig = step_source(
                        &layer.source,
                        ls,
                        t_sec,
                        v.mul,
                        self.inv_sr_f64,
                        &self.noise_white,
                        &self.noise_pink,
                        &self.noise_brown,
                        &self.click_buffers,
                    );

                    if let Some(filt) = layer.filter {
                        if !ls.has_tone && !filt.hz.is_constant() {
                            if ls.filter_countdown == 0 {
                                let hz = filt.hz.eval(t_sec, 1.0);
                                ls.filter.set_params(
                                    filt.kind,
                                    hz,
                                    filt.q,
                                    f64::from(self.sample_rate),
                                );
                                ls.filter_countdown = FILTER_UPDATE_STRIDE;
                            }
                            ls.filter_countdown = ls.filter_countdown.saturating_sub(1);
                        }
                        sig = ls.filter.process(sig);
                    }

                    if layer.drive_k > 0.0 || layer.crush_q > 0.0 {
                        sig = sig.clamp(-1.0, 1.0);
                        if layer.drive_k > 0.0 {
                            sig = (layer.drive_k * sig).tanh() * layer.drive_inv_tanh;
                        }
                        if layer.crush_q > 0.0 {
                            sig = (sig * layer.crush_q).round() / layer.crush_q;
                        }
                    }

                    if layer.am_hz > 0.0 {
                        let am = 0.5 + 0.5 * (ls.am_phase * TAU).sin() as f32;
                        ls.am_phase =
                            (ls.am_phase + f64::from(layer.am_hz) * self.inv_sr_f64).fract();
                        sig *= am;
                    }

                    mono += sig * env_gain * layer.gain * ls.tone_gain;
                    ls.sample = ls.sample.saturating_add(1);
                }

                v.elapsed = v.elapsed.saturating_add(1);
                if !v.looping && (!any_alive || v.elapsed >= v.max_samples) {
                    v.active = false;
                }

                let scaled = mono * v.gain;
                let angle = (v.pan + 1.0) * 0.5 * FRAC_PI_2;
                let vl = scaled * angle.cos();
                let vr = scaled * angle.sin();
                let rev = patch.reverb_send;

                match v.bus {
                    Bus::Music => {
                        music_l += vl;
                        music_r += vr;
                        if rev > 0.0 {
                            music_rev_l += vl * rev;
                            music_rev_r += vr * rev;
                        }
                    }
                    Bus::Ambience => {
                        amb_l += vl;
                        amb_r += vr;
                        if rev > 0.0 {
                            amb_rev_l += vl * rev;
                            amb_rev_r += vr * rev;
                        }
                    }
                    Bus::Sfx => {
                        sfx_l += vl;
                        sfx_r += vr;
                        if rev > 0.0 {
                            sfx_rev_l += vl * rev;
                            sfx_rev_r += vr * rev;
                        }
                    }
                    Bus::Ui => {
                        ui_l += vl;
                        ui_r += vr;
                        if rev > 0.0 {
                            ui_rev_l += vl * rev;
                            ui_rev_r += vr * rev;
                        }
                    }
                    Bus::Master => {
                        master_dry_l += vl;
                        master_dry_r += vr;
                    }
                }
            }

            let mut clip_mix = [[0.0f32; 2]; 5];
            self.clips.mix_frame(&mut clip_mix);
            master_dry_l += clip_mix[0][0];
            master_dry_r += clip_mix[0][1];
            music_l += clip_mix[1][0];
            music_r += clip_mix[1][1];
            amb_l += clip_mix[2][0];
            amb_r += clip_mix[2][1];
            sfx_l += clip_mix[3][0];
            sfx_r += clip_mix[3][1];
            ui_l += clip_mix[4][0];
            ui_r += clip_mix[4][1];

            let bus_master = self.bus_level[0];
            let bus_music = self.bus_level[1];
            let bus_amb = self.bus_level[2];
            let bus_sfx = self.bus_level[3];
            let bus_ui = self.bus_level[4];

            let (sfx_lim_l, sfx_lim_r) = self.sfx_limiter.process(sfx_l * bus_sfx, sfx_r * bus_sfx);

            let (rev_l, rev_r) = self.reverb.process(
                music_rev_l * bus_music
                    + amb_rev_l * bus_amb
                    + sfx_rev_l * bus_sfx
                    + ui_rev_l * bus_ui,
                music_rev_r * bus_music
                    + amb_rev_r * bus_amb
                    + sfx_rev_r * bus_sfx
                    + ui_rev_r * bus_ui,
            );

            let mix_l = (music_l * bus_music
                + amb_l * bus_amb
                + sfx_lim_l
                + ui_l * bus_ui
                + master_dry_l
                + rev_l)
                * bus_master;
            let mix_r = (music_r * bus_music
                + amb_r * bus_amb
                + sfx_lim_r
                + ui_r * bus_ui
                + master_dry_r
                + rev_r)
                * bus_master;

            let (out_l, out_r) = self.limiter.process(mix_l, mix_r);
            out[f * 2] = out_l;
            out[f * 2 + 1] = out_r;
        }
        if out.len() % 2 == 1 {
            out[out.len() - 1] = 0.0;
        }
    }
}

#[inline]
pub(crate) fn bus_index(bus: Bus) -> usize {
    match bus {
        Bus::Master => 0,
        Bus::Music => 1,
        Bus::Ambience => 2,
        Bus::Sfx => 3,
        Bus::Ui => 4,
    }
}

/// Evaluates the layer envelope in `[0, 1]`, or `None` once a non-looping envelope has ended.
/// Mirrors `audio.js` `envelope()`.
#[inline]
fn eval_env(e: &CEnv, t: f32, looping: bool) -> Option<f32> {
    let a = e.attack_s;
    let d = e.decay_s;
    let r = e.release_s;
    let sus = if looping && e.sustain == 0.0 {
        1.0
    } else {
        e.sustain
    };

    if e.reverse {
        let rise = a + d;
        let cut = 0.01 + r;
        if t < rise && rise > 0.0 {
            return Some(t / rise);
        }
        let rem = t - rise;
        if rem < cut {
            return Some((1.0 - rem / cut).max(0.0));
        }
        return None;
    }

    let t_a = a.max(0.002);
    if t < t_a {
        return Some(t / t_a);
    }

    let t_d_end = (a + d).max(t_a);
    if d > 0.0 && t < t_d_end {
        let u = (t - t_a) / (t_d_end - t_a);
        return Some(1.0 + (sus - 1.0) * u);
    }

    if looping {
        return Some(sus);
    }

    if sus > 0.0 {
        let rel = r.max(0.01);
        let rem = t - t_d_end;
        if rem < rel {
            return Some(sus * (1.0 - rem / rel).max(0.0));
        }
        None
    } else if d > 0.0 {
        None
    } else {
        let rel = r.max(0.01);
        let rem = t - t_a;
        if rem < rel {
            return Some((1.0 - rem / rel).max(0.0));
        }
        None
    }
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn step_source(
    src: &CSource,
    ls: &mut LayerState,
    t_sec: f32,
    mul: f32,
    inv_sr: f64,
    noise_white: &[f32],
    noise_pink: &[f32],
    noise_brown: &[f32],
    click_buffers: &[Vec<f32>],
) -> f32 {
    match *src {
        CSource::Osc { wave, hz } => {
            let freq = f64::from(hz.eval(t_sec, mul));
            let dt = (freq * inv_sr).clamp(0.0, 0.49);
            let p = ls.phase as f32;
            let dt32 = dt as f32;
            let sig = match wave {
                Wave::Sine => (ls.phase * TAU).sin() as f32,
                Wave::Triangle => {
                    if p < 0.25 {
                        4.0 * p
                    } else if p < 0.75 {
                        2.0 - 4.0 * p
                    } else {
                        4.0 * p - 4.0
                    }
                }
                Wave::Saw => (2.0 * p - 1.0) - poly_blep(p, dt32),
                Wave::Square => {
                    let sq = if p < 0.5 { 1.0 } else { -1.0 };
                    sq + poly_blep(p, dt32) - poly_blep((p + 0.5).fract(), dt32)
                }
            };
            ls.phase = (ls.phase + dt).fract();
            sig
        }
        CSource::Noise(color) => {
            let buf = match color {
                NoiseColor::White => noise_white,
                NoiseColor::Pink => noise_pink,
                NoiseColor::Brown => noise_brown,
            };
            sample_looped_buf(buf, &mut ls.noise_pos, f64::from(mul))
        }
        CSource::Partials { hz, len } => {
            let n = usize::from(len);
            if n == 0 {
                return 0.0;
            }
            let mut sum = 0.0f32;
            for (&freq, phase) in hz.iter().zip(ls.partials_phase.iter_mut()).take(n) {
                let dt = (f64::from(freq * mul) * inv_sr).clamp(0.0, 0.49);
                sum += (*phase * TAU).sin() as f32;
                *phase = (*phase + dt).fract();
            }
            sum / (n as f32)
        }
        CSource::Fm { hz, ratio, index } => {
            let car_base = hz.eval(t_sec, mul);
            let mod_freq = f64::from(car_base * ratio);
            let base0 = f64::from((hz.points[0] * mul).max(1.0));
            let mod_sig = (ls.mod_phase * TAU).sin();
            let car_freq = f64::from(car_base) + mod_sig * f64::from(index) * base0;
            let car_dt = (car_freq * inv_sr).clamp(-0.49, 0.49);
            let mod_dt = (mod_freq * inv_sr).clamp(0.0, 0.49);
            let sig = (ls.phase * TAU).sin() as f32;
            ls.phase = (ls.phase + car_dt).rem_euclid(1.0);
            ls.mod_phase = (ls.mod_phase + mod_dt).fract();
            sig
        }
        CSource::Clicks { buf_idx } => {
            let Some(buf) = click_buffers.get(usize::from(buf_idx)) else {
                return 0.0;
            };
            sample_looped_buf(buf, &mut ls.noise_pos, 1.0)
        }
    }
}

#[inline]
fn sample_looped_buf(buf: &[f32], pos: &mut f64, step: f64) -> f32 {
    if buf.is_empty() {
        return 0.0;
    }
    let len = buf.len();
    let len_f = len as f64;
    let p = pos.rem_euclid(len_f);
    let i0 = (p as usize).min(len - 1);
    let i1 = if i0 + 1 < len { i0 + 1 } else { 0 };
    let frac = (p - i0 as f64) as f32;
    let out = buf[i0] + (buf[i1] - buf[i0]) * frac;
    *pos = (p + step).rem_euclid(len_f);
    out
}

fn build_noise_buffer(color: NoiseColor, sample_rate: u32, rng: &mut Rng) -> Vec<f32> {
    let len = (sample_rate as usize) * 2;
    let mut d = vec![0.0f32; len];
    let (mut b0, mut b1, mut b2, mut last) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for sample in &mut d {
        let w = rng.next_bipolar();
        *sample = match color {
            NoiseColor::White => w * 0.5,
            NoiseColor::Pink => {
                b0 = 0.99765 * b0 + w * 0.099046;
                b1 = 0.963 * b1 + w * 0.2965164;
                b2 = 0.57 * b2 + w * 1.0526913;
                (b0 + b1 + b2 + w * 0.1848) * 0.11
            }
            NoiseColor::Brown => {
                last = (last + 0.02 * w) / 1.02;
                last * 3.5
            }
        };
    }
    d
}

fn build_click_buffer(lo: f32, hi: f32, sample_rate: u32, rng: &mut Rng) -> Vec<f32> {
    let len = (sample_rate as usize) * 2;
    let mut d = vec![0.0f32; len];
    let avg = ((lo + hi) * 0.5).clamp(0.0, 500.0);
    let n = (avg * 2.0).round() as usize;
    let max_at = len.saturating_sub(64).max(1);
    for _ in 0..n {
        let at = (rng.next_f32() * max_at as f32) as usize % max_at;
        let amp = 0.3 + rng.next_f32() * 0.7;
        for j in 0..48 {
            if at + j < len {
                d[at + j] += amp * rng.next_bipolar() * (1.0 - j as f32 / 48.0);
            }
        }
    }
    d
}
