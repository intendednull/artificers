//! Changes contact reports into episodes and clip lists (element sound composition, §6).
//!
//! The composer has integer state and ordered containers only. It has no clock and no random
//! source: the director gives it the frame number. Equal input gives equal output.

use std::collections::{BTreeMap, VecDeque};

use sim::TickStats;

use crate::element_sounds::{
    ACCENT_MS, CSounds, ClipSetting, Curve, Gesture, ProfileIx, Selection,
};
use crate::{ClipStart, VoiceId};

/// Frames from the first contact to the gesture.
const MEASURE_FRAMES: u64 = 4;
/// Frames without a contact that end an episode.
const END_FRAMES: u64 = 20;
const WINDOW_FRAMES: u64 = 30;
/// The frames that measure the activity of this moment.
const PULSE_FRAMES: u64 = 8;
/// The increase of the activity that plays an accent, in thousandths of a doubling.
const SURGE: u32 = 1500;
/// How much the reference activity decreases in each frame, in thousandths of a doubling.
const REFERENCE_DECAY: u32 = 100;
/// The minimum number of frames between two accents of one episode.
const ACCENT_GAP: u64 = 8;
/// The increase of the size that adds an Impact clip to an accent.
const GROWTH_STEP: u16 = 250;
/// Frames between the accents of a constant reaction: a minimum, and a variation.
const REPEAT_FRAMES: (u64, u32) = (70, 40);
/// The repetition limiter, in hundredths of a decibel: each sound of a selection makes the next
/// sound quieter, to a maximum. The attenuation decreases in each frame.
const REPEAT_ATTENUATION: i32 = 300;
const MAX_ATTENUATION: i32 = 900;
const ATTENUATION_RECOVERY: i32 = 5;
/// Maximum number of clips in the first gesture, and of accent clips that play at the same time.
const MAX_CLIPS: usize = 4;
const MAX_ACCENT_CLIPS: usize = 8;
/// The level of a product loop at size 0, in hundredths of a decibel. It is 0 dB at size 1000.
const QUIET_LOOP_CDB: i32 = -2400;
/// The variation of the playback rate, per mille, and of the gain, hundredths of a decibel.
const RATE_VARIATION: u32 = 40;
const GAIN_VARIATION: u32 = 100;
/// The fade at the end of a clip that plays only its first part.
const CUT_FADE_MS: u16 = 60;
const ACCENT_FADE_MS: u16 = 400;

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
    /// The size of the last gesture or accent, and the largest size until now.
    size: u16,
    largest: u16,
    /// The frame of the last gesture or accent.
    played: Option<u64>,
    /// The activity that a surge must exceed. See [`CSounds::activity`].
    reference: u32,
    /// The number of gestures and accents.
    accents: u32,
    /// The last frames of the accent clips that play.
    accent_ends: Vec<u64>,
    voice: Option<VoiceId>,
    curve: Option<(u64, Curve)>,
}

/// Clips that the director must play. If `voice` does not play, the director starts a new voice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Action {
    pub number: u32,
    pub size: u16,
    pub position: (i32, i32),
    pub voice: Option<VoiceId>,
    pub clips: Vec<ClipStart>,
}

#[derive(Clone, Debug)]
pub(crate) struct Composer {
    pub sounds: CSounds,
    frame: BTreeMap<Selection, Contacts>,
    episodes: Vec<Episode>,
    next_number: u32,
    /// The attenuation of each selection after its last sound, and the frame of that sound.
    attenuation: BTreeMap<Selection, (i32, u64)>,
}

impl Composer {
    pub fn new(sounds: CSounds) -> Composer {
        Composer {
            sounds,
            frame: BTreeMap::new(),
            episodes: Vec::new(),
            next_number: 0,
            attenuation: BTreeMap::new(),
        }
    }

    pub fn reset(&mut self) {
        self.frame.clear();
        self.episodes.clear();
        self.attenuation.clear();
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

    /// Applies the contacts of the frame. The largest reactions are first in the result.
    pub fn step(&mut self, now: u64) -> Vec<Action> {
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
                    largest: 0,
                    played: None,
                    reference: 0,
                    accents: 0,
                    accent_ends: Vec::new(),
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
        }
        let mut actions = Vec::new();
        for e in &mut self.episodes {
            while e.window.front().is_some_and(|w| now >= w.0 + WINDOW_FRAMES) {
                e.window.pop_front();
            }
            let clips = match e.played {
                None if now < e.first + MEASURE_FRAMES => continue,
                None => gesture(&self.sounds, e, &mut self.attenuation, now),
                Some(last) => accent(&self.sounds, e, &mut self.attenuation, last, now),
            };
            if !clips.is_empty() {
                actions.push(Action {
                    number: e.number,
                    size: e.size,
                    position: e.position,
                    voice: e.voice,
                    clips,
                });
            }
        }
        self.episodes.retain(|e| now < e.last + END_FRAMES);
        self.attenuation
            .retain(|_, &mut (cdb, frame)| recovered(cdb, now - frame) > 0);
        actions.sort_by_key(|a| (core::cmp::Reverse(a.size), a.number));
        actions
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
        let product = self.sounds.is_product(profile);
        let level = |e: &Episode| {
            let activity = self.sounds.size_of_activity(e.reference);
            if product {
                e.played?;
                let cdb = QUIET_LOOP_CDB - QUIET_LOOP_CDB * i32::from(activity) / 1000;
                return (e.selection.gesture != Gesture::Ignite).then(|| self.sounds.gain(cdb));
            }
            let (start, curve) = e.curve.filter(|_| e.selection.target == Some(profile))?;
            let ms = now.saturating_sub(start).saturating_mul(1000) / 60;
            let change = 1000 - u32::from(curve.level(ms.min(60_000) as u32));
            // The target returns when the reaction becomes weaker.
            let strength = u32::from(activity.min(e.largest));
            Some((1000 - change * strength / u32::from(e.largest.max(1))) as u16)
        };
        self.episodes
            .iter()
            .filter_map(|e| Some((e.size, level(e)?, e.position)))
            .max_by_key(|&(size, _, _)| size)
            .map(|(_, level, position)| (level, position))
    }
}

/// The contacts of the last `frames` frames.
fn contacts_in(e: &Episode, now: u64, frames: u64) -> u32 {
    let recent = e.window.iter().filter(|w| now < w.0 + frames);
    recent.fold(0u32, |n, w| n.saturating_add(w.1))
}

/// The first sound of an episode, at its measured size.
fn gesture(
    sounds: &CSounds,
    e: &mut Episode,
    attenuation: &mut BTreeMap<Selection, (i32, u64)>,
    now: u64,
) -> Vec<ClipStart> {
    e.size = sounds.size_of(contacts_in(e, now, WINDOW_FRAMES));
    e.largest = e.size;
    e.reference = sounds.activity(contacts_in(e, now, PULSE_FRAMES));
    let mut settings = sounds.clips_at(e.selection.gesture, e.size);
    settings.truncate(MAX_CLIPS);
    let cdb = attenuate(attenuation, e.selection, now);
    play(sounds, e, settings, cdb, CUT_FADE_MS, now)
}

/// Follows the activity of an episode. Returns the clips of an accent, or no clips.
fn accent(
    sounds: &CSounds,
    e: &mut Episode,
    attenuation: &mut BTreeMap<Selection, (i32, u64)>,
    last: u64,
    now: u64,
) -> Vec<ClipStart> {
    let contacts = contacts_in(e, now, PULSE_FRAMES);
    let activity = sounds.activity(contacts);
    e.accent_ends.retain(|&end| end > now);
    let wait = REPEAT_FRAMES.0 + u64::from(scatter(e.number ^ e.accents) % REPEAT_FRAMES.1);
    let repeat = contacts > 0 && now >= last + wait && e.selection.gesture != Gesture::Ignite;
    if activity >= e.reference + SURGE || repeat {
        let size = sounds.size_of_activity(activity);
        let larger = size >= e.largest.saturating_add(GROWTH_STEP);
        let settings = sounds.accent_clips(e.selection.gesture, size, larger);
        let free = MAX_ACCENT_CLIPS.saturating_sub(e.accent_ends.len());
        if now < last + ACCENT_GAP || settings.len() > free {
            return Vec::new();
        }
        e.size = size;
        e.largest = e.largest.max(size);
        e.reference = activity;
        for c in &settings {
            let ms = u64::from(c.delay_ms) + u64::from(c.length().unwrap_or(ACCENT_MS));
            e.accent_ends.push(now + ms * 60 / 1000);
        }
        if larger
            && let (Some((_, c)), Some(next)) =
                (&mut e.curve, sounds.curve_at(e.selection.gesture, size))
        {
            *c = next;
        }
        // A reaction that becomes larger keeps its full level.
        let cdb = attenuate(attenuation, e.selection, now);
        let cdb = if larger { 0 } else { cdb };
        return play(sounds, e, settings, cdb, ACCENT_FADE_MS, now);
    }
    if activity < e.reference {
        e.reference = activity.max(e.reference.saturating_sub(REFERENCE_DECAY));
    }
    Vec::new()
}

fn recovered(cdb: i32, frames: u64) -> i32 {
    (cdb - ATTENUATION_RECOVERY * frames.min(10_000) as i32).max(0)
}

/// The attenuation of the next sound of `selection`. Adds the attenuation of that sound.
fn attenuate(all: &mut BTreeMap<Selection, (i32, u64)>, selection: Selection, now: u64) -> i32 {
    let (cdb, frame) = all.get(&selection).copied().unwrap_or((0, now));
    let current = recovered(cdb, now - frame);
    let next = (current + REPEAT_ATTENUATION).min(MAX_ATTENUATION);
    all.insert(selection, (next, now));
    current
}

/// Selects the clips for `settings`, with the variation of the gesture or accent.
fn play(
    sounds: &CSounds,
    e: &mut Episode,
    settings: Vec<ClipSetting>,
    attenuation_cdb: i32,
    fade_ms: u16,
    now: u64,
) -> Vec<ClipStart> {
    let seed = scatter(e.number.wrapping_add(e.accents.wrapping_mul(65_537)));
    let rate_change = (seed & 0xFFFF) % (2 * RATE_VARIATION + 1);
    let gain_change = (seed >> 16) % (2 * GAIN_VARIATION + 1);
    let mut out = Vec::with_capacity(settings.len());
    for c in settings {
        // Each role takes its clips in turn.
        let turn = e
            .number
            .wrapping_add(e.accents)
            .wrapping_add(out.len() as u32);
        let Some((clip, clip_cdb)) = sounds.clip(e.selection, c.role, turn) else {
            continue;
        };
        let rate = u32::from(c.rate) * (1000 - RATE_VARIATION + rate_change) / 1000;
        let variation = gain_change as i32 - GAIN_VARIATION as i32;
        out.push(ClipStart {
            clip: clip.to_owned(),
            delay_ms: c.delay_ms,
            rate: rate as u16,
            gain: sounds.gain(c.gain_cdb + clip_cdb + variation - attenuation_cdb),
            length_ms: c.length(),
            fade_out_ms: if c.length().is_some() { fade_ms } else { 0 },
        });
    }
    e.accents = e.accents.wrapping_add(1);
    e.played = Some(now);
    out
}

/// A fixed, well-distributed value for each number.
fn scatter(n: u32) -> u32 {
    let mut h = n.wrapping_add(1).wrapping_mul(2_654_435_761);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^ (h >> 13)
}
