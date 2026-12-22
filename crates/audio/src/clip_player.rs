//! Clip playback for the native synthesizer. The browser equivalent is in `audio.js`
//! (`startClips`, `addClips`, `retireAtEnd`).
//!
//! A different thread decodes the clips and puts them in the [`ClipStore`] one time. The audio
//! thread only reads the store. [`ClipPlayer`] does not allocate, lock or panic after
//! [`ClipPlayer::new`].

use std::f32::consts::FRAC_PI_2;
use std::sync::{Arc, OnceLock};

use crate::{Bus, VoiceId};

/// The maximum number of clip voices, with the voices that fade out.
const MAX_CLIP_VOICES: usize = 32;
/// The maximum number of clips in one voice. The composer uses 4 clips and 8 accents.
const MAX_VOICE_CLIPS: usize = 12;
/// A voice without clips stops after this time.
const IDLE_S: f32 = 0.05;
/// The fade of a stopped loop, and of a stopped one-shot voice.
const LOOP_RELEASE_S: f32 = 0.1;
const RELEASE_S: f32 = 0.03;

/// The index of a clip in the [`ClipBank`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClipId(pub u8);

/// The decoded mono clips. The index of a clip is its [`ClipId`].
pub struct ClipBank {
    sample_rate: u32,
    clips: Vec<Vec<f32>>,
}

/// The decoded clips, which are empty until the decoder thread sets them.
pub type ClipStore = Arc<OnceLock<ClipBank>>;

impl ClipBank {
    pub fn new(sample_rate: u32, clips: Vec<Vec<f32>>) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            clips,
        }
    }

    /// The samples of each clip.
    pub fn clips(&self) -> &[Vec<f32>] {
        &self.clips
    }
}

/// One clip of a voice, from [`crate::ClipStart`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipEntry {
    pub clip: ClipId,
    pub delay_ms: u16,
    pub rate: u16,
    pub gain: u16,
    /// 0: the complete clip.
    pub length_ms: u16,
    pub fade_out_ms: u16,
}

#[derive(Clone, Copy)]
struct PlayingClip {
    clip: ClipId,
    /// Output frames before the clip starts.
    delay: u32,
    /// Output frames since the start of the clip.
    elapsed: u32,
    /// Position in the clip, and the advance for each output frame.
    position: f64,
    step: f64,
    gain: f32,
    /// Output frames until the end. `u32::MAX`: the end of the clip.
    length: u32,
    fade: u32,
}

impl PlayingClip {
    /// The next sample, or `None` after the end.
    #[inline]
    fn next(&mut self, bank: &ClipBank, looping: bool) -> Option<f32> {
        if self.delay > 0 {
            self.delay -= 1;
            return Some(0.0);
        }
        let samples = bank.clips.get(usize::from(self.clip.0))?;
        let len = samples.len();
        if looping && len > 0 && self.position >= len as f64 {
            self.position %= len as f64;
        }
        let i = self.position as usize;
        let a = *samples.get(i)?;
        let b = match samples.get(i + 1) {
            Some(&b) => b,
            None if looping => samples[0],
            None => 0.0,
        };
        let mut gain = self.gain;
        if !looping && self.length != u32::MAX {
            let left = self.length.saturating_sub(self.elapsed);
            if left == 0 {
                return None;
            }
            gain *= (left as f32 / self.fade as f32).min(1.0);
        }
        let part = (self.position - i as f64) as f32;
        self.position += self.step;
        self.elapsed = self.elapsed.saturating_add(1);
        Some((a + (b - a) * part) * gain)
    }
}

#[derive(Clone, Copy)]
struct ClipVoice {
    active: bool,
    id: VoiceId,
    seq: u64,
    bus: Bus,
    looping: bool,
    gain: f32,
    target_gain: f32,
    pan: f32,
    target_pan: f32,
    /// Frames until the end of the fade, and the gain that each frame removes.
    release: Option<(u32, f32)>,
    idle: u32,
    clips: [Option<PlayingClip>; MAX_VOICE_CLIPS],
}

const SILENT_VOICE: ClipVoice = ClipVoice {
    active: false,
    id: VoiceId(0),
    seq: 0,
    bus: Bus::Sfx,
    looping: false,
    gain: 0.0,
    target_gain: 0.0,
    pan: 0.0,
    target_pan: 0.0,
    release: None,
    idle: 0,
    clips: [None; MAX_VOICE_CLIPS],
};

/// The clip voices of the synthesizer.
pub(crate) struct ClipPlayer {
    sample_rate: f32,
    smooth: f32,
    store: ClipStore,
    voices: Box<[ClipVoice; MAX_CLIP_VOICES]>,
    next_seq: u64,
}

impl ClipPlayer {
    /// `smooth` is the change of the gain and the pan for each frame.
    pub fn new(sample_rate: u32, smooth: f32) -> Self {
        Self {
            sample_rate: sample_rate as f32,
            smooth,
            store: ClipStore::default(),
            voices: Box::new([SILENT_VOICE; MAX_CLIP_VOICES]),
            next_seq: 0,
        }
    }

    pub fn store(&self) -> ClipStore {
        Arc::clone(&self.store)
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    fn frames(&self, ms: u16) -> u32 {
        (f32::from(ms) * 0.001 * self.sample_rate).round() as u32
    }

    fn find(&mut self, id: VoiceId) -> Option<&mut ClipVoice> {
        self.voices
            .iter_mut()
            .find(|v| v.active && v.release.is_none() && v.id == id)
    }

    /// Starts a voice without clips. If `restart` is false and the voice plays, the function
    /// only sets the gain and the pan.
    pub fn start(
        &mut self,
        id: VoiceId,
        bus: Bus,
        gain: u16,
        pan: i16,
        looping: bool,
        restart: bool,
    ) {
        if self.store.get().is_none() {
            return;
        }
        if !restart && self.find(id).is_some() {
            self.set(id, gain, pan);
            return;
        }
        self.next_seq = self.next_seq.wrapping_add(1);
        let seq = self.next_seq;
        let (gain, pan) = levels(gain, pan);
        // Use the same voice again, then a free voice, then the oldest voice that fades out,
        // then the oldest voice.
        let slot = self.voices.iter_mut().min_by_key(|v| {
            let rank = match (v.active, v.release.is_some()) {
                (true, false) if v.id == id => 0,
                (false, _) => 1,
                (true, true) => 2,
                (true, false) => 3,
            };
            (rank, v.seq)
        });
        if let Some(v) = slot {
            *v = ClipVoice {
                active: true,
                id,
                seq,
                bus,
                looping,
                gain,
                target_gain: gain,
                pan,
                target_pan: pan,
                ..SILENT_VOICE
            };
        }
    }

    pub fn add(&mut self, id: VoiceId, entry: ClipEntry) {
        let Some(bank_rate) = self.store.get().map(|b| b.sample_rate) else {
            return;
        };
        let clip = PlayingClip {
            clip: entry.clip,
            delay: self.frames(entry.delay_ms),
            elapsed: 0,
            position: 0.0,
            step: f64::from(entry.rate) * 0.001 * f64::from(bank_rate)
                / f64::from(self.sample_rate),
            gain: f32::from(entry.gain) * 0.001,
            length: match entry.length_ms {
                0 => u32::MAX,
                ms => self.frames(ms),
            },
            fade: self.frames(entry.fade_out_ms.min(entry.length_ms)).max(1),
        };
        let Some(v) = self.find(id) else {
            return;
        };
        v.idle = 0;
        // Use a free position, or replace the clip that played for the longest time.
        let slot = v
            .clips
            .iter_mut()
            .max_by_key(|c| c.as_ref().map_or(u32::MAX, |c| c.elapsed));
        if let Some(slot) = slot {
            *slot = Some(clip);
        }
    }

    pub fn set(&mut self, id: VoiceId, gain: u16, pan: i16) {
        if let Some(v) = self.find(id) {
            (v.target_gain, v.target_pan) = levels(gain, pan);
        }
    }

    pub fn stop(&mut self, id: VoiceId) {
        let sample_rate = self.sample_rate;
        if let Some(v) = self.find(id) {
            let seconds = if v.looping { LOOP_RELEASE_S } else { RELEASE_S };
            let frames = (seconds * sample_rate).max(1.0);
            v.release = Some((frames as u32, v.gain / frames));
        }
    }

    /// Adds the next stereo frame of each voice to `mix`, which has one item for each bus.
    #[inline]
    pub fn mix_frame(&mut self, mix: &mut [[f32; 2]; 5]) {
        let Some(bank) = self.store.get() else {
            return;
        };
        let max_idle = (IDLE_S * self.sample_rate) as u32;
        for v in self.voices.iter_mut().filter(|v| v.active) {
            if let Some((left, change)) = &mut v.release {
                if *left == 0 {
                    v.active = false;
                    continue;
                }
                *left -= 1;
                v.gain = (v.gain - *change).max(0.0);
            } else {
                v.gain += self.smooth * (v.target_gain - v.gain);
                v.pan += self.smooth * (v.target_pan - v.pan);
            }
            let mut mono = 0.0;
            let mut playing = false;
            for slot in &mut v.clips {
                let Some(clip) = slot else {
                    continue;
                };
                match clip.next(bank, v.looping) {
                    Some(sample) => {
                        mono += sample;
                        playing = true;
                    }
                    None => *slot = None,
                }
            }
            if !playing {
                v.idle += 1;
                if v.idle > max_idle {
                    v.active = false;
                }
                continue;
            }
            v.idle = 0;
            let angle = (v.pan + 1.0) * 0.5 * FRAC_PI_2;
            let out = &mut mix[crate::synth::bus_index(v.bus)];
            out[0] += mono * v.gain * angle.cos();
            out[1] += mono * v.gain * angle.sin();
        }
    }
}

fn levels(gain: u16, pan: i16) -> (f32, f32) {
    (
        f32::from(gain) * 0.001,
        (f32::from(pan) * 0.001).clamp(-1.0, 1.0),
    )
}
