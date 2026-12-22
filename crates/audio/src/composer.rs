//! Changes contact reports into episodes and clip lists (element sound composition, §6).
//!
//! The composer has integer state and ordered containers only. It has no clock and no random
//! source: the director gives it the frame number. Equal input gives equal output.

use std::collections::{BTreeMap, VecDeque};

use sim::TickStats;

use crate::element_sounds::{CSounds, ClipSetting, Curve, Gesture, ProfileIx, Selection};
use crate::{ClipStart, VoiceId};

/// Frames from the first contact to the gesture.
const MEASURE_FRAMES: u64 = 4;
/// Frames after the gesture in which the reaction can add clips.
const GROWTH_FRAMES: u64 = 45;
const GROWTH_STEP: u16 = 250;
const MAX_GROWTH: u8 = 2;
/// Frames without a contact that end an episode.
const END_FRAMES: u64 = 20;
const WINDOW_FRAMES: u64 = 30;
/// Maximum number of clips in one voice.
const MAX_CLIPS: usize = 7;
/// The variation of the playback rate, per mille, and of the gain, hundredths of a decibel.
const RATE_VARIATION: u32 = 40;
const GAIN_VARIATION: u32 = 100;
/// The fade at the end of a clip that plays only its first part.
const CUT_FADE_MS: u16 = 60;

#[derive(Clone, Copy, Debug, Default)]
struct Contacts {
    count: u32,
    x_sum: u64,
    y_sum: u64,
}

#[derive(Clone, Debug)]
struct Episode {
    selection: Selection,
    number: u32,
    first: u64,
    last: u64,
    /// `(frame, contacts)` of the last [`WINDOW_FRAMES`] frames.
    window: VecDeque<(u64, u32)>,
    position: (i32, i32),
    /// The largest size until now.
    size: u16,
    /// The size of the last clips that the episode played.
    played_size: Option<u16>,
    growth: u8,
    clips: usize,
    voice: Option<VoiceId>,
    curve: Option<(u64, Curve)>,
}

/// What the director must do for an episode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Start {
        number: u32,
        size: u16,
        position: (i32, i32),
        clips: Vec<ClipStart>,
    },
    Add {
        voice: VoiceId,
        clips: Vec<ClipStart>,
    },
    /// The reaction continues after its growth: apply the rules for sustained reactions.
    Sustain { contacts: u32, x: i32 },
}

#[derive(Clone, Debug)]
pub(crate) struct Composer {
    pub sounds: CSounds,
    frame: BTreeMap<Selection, Contacts>,
    episodes: Vec<Episode>,
    next_number: u32,
}

impl Composer {
    pub fn new(sounds: CSounds) -> Composer {
        Composer {
            sounds,
            frame: BTreeMap::new(),
            episodes: Vec::new(),
            next_number: 0,
        }
    }

    pub fn reset(&mut self) {
        self.frame.clear();
        self.episodes.clear();
    }

    /// Adds the contacts of one simulation tick.
    pub fn record(&mut self, stats: &TickStats) {
        for c in stats.contacts() {
            if let Some(selection) = self.sounds.select(c) {
                let f = self.frame.entry(selection).or_default();
                f.count = f.count.saturating_add(c.count);
                f.x_sum = f.x_sum.saturating_add(c.x_sum);
                f.y_sum = f.y_sum.saturating_add(c.y_sum);
            }
        }
    }

    /// Applies the contacts of the frame. The largest reactions start first.
    pub fn step(&mut self, now: u64) -> Vec<Action> {
        let mut starts = Vec::new();
        let mut actions = Vec::new();
        for (selection, c) in core::mem::take(&mut self.frame) {
            let mean = |sum: u64| (sum / u64::from(c.count.max(1))) as i32;
            let position = (mean(c.x_sum), mean(c.y_sum));
            let i = self.episodes.iter().position(|e| e.selection == selection);
            let i = i.unwrap_or_else(|| {
                self.episodes.push(Episode {
                    selection,
                    number: self.next_number,
                    first: now,
                    last: now,
                    window: VecDeque::new(),
                    position,
                    size: 0,
                    played_size: None,
                    growth: 0,
                    clips: 0,
                    voice: None,
                    curve: None,
                });
                self.next_number = self.next_number.wrapping_add(1);
                self.episodes.len() - 1
            });
            let e = &mut self.episodes[i];
            e.last = now;
            e.position = position;
            e.window.push_back((now, c.count));
            if now >= e.first + MEASURE_FRAMES + GROWTH_FRAMES
                && selection.gesture != Gesture::Ignite
            {
                actions.push(Action::Sustain {
                    contacts: c.count,
                    x: position.0,
                });
            }
        }
        let sounds = &self.sounds;
        for e in &mut self.episodes {
            while e.window.front().is_some_and(|w| now >= w.0 + WINDOW_FRAMES) {
                e.window.pop_front();
            }
            let count = e.window.iter().fold(0u32, |n, w| n.saturating_add(w.1));
            e.size = e.size.max(sounds.size_of(count));
            let gesture = e.selection.gesture;
            match e.played_size {
                None if now >= e.first + MEASURE_FRAMES => {
                    e.played_size = Some(e.size);
                    let clips = clip_starts(sounds, e, sounds.clips_at(gesture, e.size), MAX_CLIPS);
                    e.clips = clips.len();
                    starts.push(Action::Start {
                        number: e.number,
                        size: e.size,
                        position: e.position,
                        clips,
                    });
                }
                Some(played)
                    if sounds.grows(gesture)
                        && e.growth < MAX_GROWTH
                        && e.size >= played + GROWTH_STEP
                        && now < e.first + MEASURE_FRAMES + GROWTH_FRAMES =>
                {
                    e.played_size = Some(e.size);
                    e.growth += 1;
                    let Some(voice) = e.voice else { continue };
                    let settings = sounds.growth_clips(gesture, e.size);
                    let clips = clip_starts(sounds, e, settings, MAX_CLIPS - e.clips);
                    e.clips += clips.len();
                    if let (Some((_, c)), Some(next)) =
                        (&mut e.curve, sounds.curve_at(gesture, e.size))
                    {
                        *c = next;
                    }
                    if !clips.is_empty() {
                        actions.push(Action::Add { voice, clips });
                    }
                }
                _ => {}
            }
        }
        self.episodes.retain(|e| now < e.last + END_FRAMES);
        starts.sort_by_key(|a| match a {
            Action::Start { number, size, .. } => (core::cmp::Reverse(*size), *number),
            _ => (core::cmp::Reverse(0), 0),
        });
        starts.append(&mut actions);
        starts
    }

    /// The director started the voice of an episode. The target loop follows its curve from now.
    pub fn started(&mut self, number: u32, voice: VoiceId, now: u64) {
        if let Some(e) = self.episodes.iter_mut().find(|e| e.number == number) {
            e.voice = Some(voice);
            e.curve = self
                .sounds
                .curve_at(e.selection.gesture, e.size)
                .map(|c| (now, c));
        }
    }

    /// The size of the episode that uses `voice`. An episode that ended has size 0.
    pub fn size_of_voice(&self, voice: VoiceId) -> u16 {
        self.episodes
            .iter()
            .find(|e| e.voice == Some(voice))
            .map_or(0, |e| e.size)
    }

    /// The level of the loop of `profile` in per mille, and the position of the largest reaction,
    /// or `None` if no episode changes that loop.
    pub fn loop_level(&self, profile: ProfileIx, now: u64) -> Option<(u16, (i32, i32))> {
        let active = self
            .episodes
            .iter()
            .filter(|e| e.selection.target == Some(profile));
        active
            .filter_map(|e| {
                let (start, curve) = e.curve?;
                let ms = now.saturating_sub(start).saturating_mul(1000) / 60;
                Some((e.size, curve.level(ms.min(60_000) as u32), e.position))
            })
            .max_by_key(|&(size, _, _)| size)
            .map(|(_, level, position)| (level, position))
    }
}

/// Selects the clips for `settings`, with the variation of the episode.
fn clip_starts(
    sounds: &CSounds,
    e: &Episode,
    settings: Vec<ClipSetting>,
    limit: usize,
) -> Vec<ClipStart> {
    let seed = scatter(e.number);
    let rate_change = (seed & 0xFFFF) % (2 * RATE_VARIATION + 1);
    let gain_change = (seed >> 16) % (2 * GAIN_VARIATION + 1);
    let mut out = Vec::with_capacity(settings.len().min(limit));
    for (i, c) in settings.into_iter().take(limit).enumerate() {
        let turn = e.number.wrapping_add((e.clips + i) as u32);
        let Some((clip, clip_cdb)) = sounds.clip(e.selection, c.role, turn) else {
            continue;
        };
        let rate = u32::from(c.rate) * (1000 - RATE_VARIATION + rate_change) / 1000;
        let cdb = c.gain_cdb + clip_cdb + gain_change as i32 - GAIN_VARIATION as i32;
        out.push(ClipStart {
            clip: clip.to_owned(),
            delay_ms: c.delay_ms,
            rate: rate as u16,
            gain: sounds.gain(cdb),
            length_ms: c.length(),
            fade_out_ms: if c.length().is_some() { CUT_FADE_MS } else { 0 },
        });
    }
    out
}

/// A fixed, well-distributed value for each episode number.
fn scatter(n: u32) -> u32 {
    let mut h = n.wrapping_add(1).wrapping_mul(2_654_435_761);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^ (h >> 13)
}
