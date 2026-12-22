//! `content/element-sounds.ron`: the profiles of the elements and the gestures of the reactions.
//!
//! The file uses decibels, names and milliseconds. [`ElementSounds::compile`] checks the names and
//! converts the values to the integers that the composer uses.

use serde::{Deserialize, Serialize};
use sim::tables::{ReactionVerb, ReactionVerbs};
use sim::{ContactStat, MatId, SfxClass};

use crate::ConfigError;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElementSounds {
    pub reaction_class: String,
    pub ignition_class: String,
    pub size: SizeRange,
    /// The same for the liquid cells that fall at the same time.
    pub falling: SizeRange,
    pub voice: ComposedVoice,
    /// The gain of the Impact clip in an accent, relative to the largest gesture.
    pub growth_impact_db: f32,
    pub profiles: Vec<Profile>,
    pub gestures: Vec<GestureRule>,
    #[serde(default)]
    pub overrides: Vec<Override>,
}

/// The contact counts that give size 0 and size 1000.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizeRange {
    pub first: u32,
    pub full: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposedVoice {
    pub priority: u8,
    pub length_frames: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Temperature {
    Hot,
    Cold,
    #[default]
    Neutral,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ClipRole {
    /// The continuous sound of the target.
    Loop,
    /// The continuous sound of a liquid that moves.
    Flow,
    /// The same for a large quantity. It replaces `Flow` when the quantity increases.
    Rush,
    /// One drop of a liquid.
    Drop,
    /// The start of a fire. From the target.
    Burst,
    /// The impact of the agent.
    Splash,
    /// A large quantity of the agent that lands. An agent without this role uses `Splash`.
    Crash,
    /// The product of the reaction.
    Quench,
    /// Shared weight for large reactions.
    Impact,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub materials: Vec<String>,
    #[serde(default)]
    pub temperature: Temperature,
    /// Director patches that already play the loop of this profile. If there are none, the
    /// composer starts the loop.
    #[serde(default)]
    pub loop_patches: Vec<String>,
    /// The profile that supplies the `Pour` sounds of this liquid. The default is this profile.
    #[serde(default)]
    pub pours_as: Option<String>,
    pub clips: Vec<ProfileClip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileClip {
    pub name: String,
    pub role: ClipRole,
    pub gain_db: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Gesture {
    Ignite,
    Douse,
    Exchange,
    Melt,
    /// A liquid lands. The count is the number of cells that landed.
    Pour,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GestureRule {
    pub gesture: Gesture,
    /// The size range of this gesture. The default is [`ElementSounds::size`].
    #[serde(default)]
    pub size: Option<SizeRange>,
    pub drip: Anchor,
    pub splash: Anchor,
    pub flood: Anchor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub clips: Vec<AnchorClip>,
    /// Two points of (time in ms, level in percent).
    #[serde(default)]
    pub target_loop: Option<((u16, u16), (u16, u16))>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnchorClip {
    pub role: ClipRole,
    pub rate: f32,
    pub gain_db: f32,
    #[serde(default)]
    pub delay_ms: u16,
    /// Play only the first part of the clip.
    #[serde(default)]
    pub length_ms: Option<u16>,
}

/// A fixed gesture for one pair of materials, in the two directions. It has no target loop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Override {
    pub a: String,
    pub b: String,
    pub gesture: Gesture,
}

/// The gain of a clip that only one of two anchors uses, at the anchor that does not use it.
const SILENT_CDB: i32 = -4000;
/// The length that stands for "the complete clip" during interpolation.
const COMPLETE_MS: u16 = 3000;

/// The length of an accent clip.
pub(crate) const ACCENT_MS: u16 = 900;

pub(crate) type ProfileIx = u8;

/// The integer form of [`ElementSounds`].
#[derive(Clone, Debug)]
pub(crate) struct CSounds {
    reaction_class: SfxClass,
    ignition_class: SfxClass,
    size: SizeRange,
    falling: SizeRange,
    pub voice: ComposedVoice,
    growth_impact_cdb: i32,
    pub profiles: Vec<CProfile>,
    gestures: Vec<CGesture>,
    overrides: Vec<(MatId, MatId, Gesture)>,
    /// The profile of each material.
    by_material: Vec<Option<ProfileIx>>,
    /// Linear gain in per mille for each 0.1 dB from -60 dB to +12 dB.
    gain_table: Vec<u16>,
}

#[derive(Clone, Debug)]
pub(crate) struct CProfile {
    temperature: Temperature,
    /// The profile of the `Pour` sounds, or `None` if it has none.
    pour: Option<ProfileIx>,
    pub loop_patches: Vec<String>,
    clips: Vec<(String, ClipRole, i32)>,
}

#[derive(Clone, Debug)]
struct CGesture {
    gesture: Gesture,
    size: SizeRange,
    anchors: [CAnchor; 3],
}

#[derive(Clone, Debug, Default)]
struct CAnchor {
    clips: Vec<ClipSetting>,
    curve: Option<Curve>,
}

/// One clip of a gesture at one size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClipSetting {
    pub role: ClipRole,
    /// Playback rate in per mille.
    pub rate: u16,
    /// Gain in hundredths of a decibel.
    pub gain_cdb: i32,
    pub delay_ms: u16,
    /// [`COMPLETE_MS`] or more: the complete clip.
    length_ms: u16,
}

impl ClipSetting {
    pub fn length(&self) -> Option<u16> {
        (self.length_ms < COMPLETE_MS).then_some(self.length_ms)
    }
}

/// The level of the target loop after the gesture starts: (time in ms, per mille).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Curve([(u16, u16); 2]);

impl Curve {
    /// The level at `ms`. The curve starts at 1000 and holds its last level.
    pub fn level(&self, ms: u32) -> u16 {
        let mut from = (0u16, 1000u16);
        for to in self.0 {
            if ms < u32::from(to.0) {
                let t = ms.saturating_sub(u32::from(from.0));
                return mix(from.1, to.1, t, u32::from(to.0 - from.0));
            }
            from = to;
        }
        from.1
    }
}

/// The sounds that one contact selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Selection {
    pub gesture: Gesture,
    pub target: Option<ProfileIx>,
    pub agent: Option<ProfileIx>,
}

fn mix(from: u16, to: u16, t: u32, span: u32) -> u16 {
    mix_i32(i32::from(from), i32::from(to), t, span) as u16
}

fn mix_i32(from: i32, to: i32, t: u32, span: u32) -> i32 {
    let (t, span) = (i64::from(t), i64::from(span.max(1)));
    (i64::from(from) + (i64::from(to) - i64::from(from)) * t / span) as i32
}

/// `1000 * log2(n)`, linear between powers of two. It never decreases when `n` increases.
fn log2_milli(n: u32) -> u32 {
    let n = n.max(1);
    let whole = n.ilog2();
    let rest = (u64::from(n - (1 << whole)) * 1000) >> whole;
    whole * 1000 + rest as u32
}

impl ElementSounds {
    pub fn from_ron(text: &str) -> Result<ElementSounds, ConfigError> {
        ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .map_err(|e| ConfigError::Parse(format!("element-sounds.ron: {e}")))
    }

    /// The names of all the clips, in the order of the file.
    pub fn clip_names(&self) -> Vec<&str> {
        self.profiles
            .iter()
            .flat_map(|p| p.clips.iter().map(|c| c.name.as_str()))
            .collect()
    }

    pub(crate) fn compile<S: AsRef<str>, M: AsRef<str>>(
        &self,
        class_names: &[S],
        material_names: &[M],
    ) -> Result<CSounds, ConfigError> {
        let invalid = |m: String| ConfigError::Invalid(format!("element sounds: {m}"));
        let class = |name: &str| {
            class_names
                .iter()
                .position(|n| n.as_ref() == name)
                .map(|i| i as SfxClass)
                .ok_or_else(|| ConfigError::UnknownClass(name.to_owned()))
        };
        let material = |name: &str| {
            material_names
                .iter()
                .position(|n| n.as_ref() == name)
                .ok_or_else(|| invalid(format!("unknown material `{name}`")))
        };
        let sizes = self.gestures.iter().filter_map(|g| g.size);
        if sizes
            .chain([self.size, self.falling])
            .any(|s| s.first == 0 || s.full <= s.first)
        {
            return Err(invalid("size: 0 < first < full is necessary".into()));
        }
        if self.voice.length_frames == 0 {
            return Err(invalid("voice: length_frames must be > 0".into()));
        }
        let mut by_material = vec![None; material_names.len()];
        let mut profiles = Vec::with_capacity(self.profiles.len());
        let mut names: Vec<&str> = Vec::new();
        for (i, p) in self.profiles.iter().enumerate() {
            for m in &p.materials {
                let slot = &mut by_material[material(m)?];
                if slot.replace(i as ProfileIx).is_some() {
                    return Err(invalid(format!("material `{m}` is in two profiles")));
                }
            }
            for c in &p.clips {
                if names.contains(&c.name.as_str()) {
                    return Err(invalid(format!("clip `{}` is defined twice", c.name)));
                }
                names.push(&c.name);
            }
            let source = match &p.pours_as {
                None => i,
                Some(name) => self
                    .profiles
                    .iter()
                    .position(|q| &q.name == name)
                    .ok_or_else(|| invalid(format!("unknown profile `{name}`")))?,
            };
            let flows = |c: &ProfileClip| c.role == ClipRole::Flow;
            let has_flow = self.profiles[source].clips.iter().any(flows);
            profiles.push(CProfile {
                temperature: p.temperature,
                pour: has_flow.then_some(source as ProfileIx),
                loop_patches: p.loop_patches.clone(),
                clips: p
                    .clips
                    .iter()
                    .map(|c| (c.name.clone(), c.role, centibels(c.gain_db)))
                    .collect(),
            });
        }
        let mut gestures: Vec<CGesture> = Vec::with_capacity(self.gestures.len());
        for g in &self.gestures {
            if gestures.iter().any(|h| h.gesture == g.gesture) {
                return Err(invalid(format!("gesture {:?} is defined twice", g.gesture)));
            }
            let anchors = [&g.drip, &g.splash, &g.flood];
            for a in anchors {
                if let Some((p, q)) = a.target_loop
                    && (p.0 == 0 || q.0 <= p.0 || p.1 > 100 || q.1 > 100)
                {
                    return Err(invalid(format!("gesture {:?}: bad target_loop", g.gesture)));
                }
                if a.clips.iter().any(|c| !(0.25..=4.0).contains(&c.rate)) {
                    return Err(invalid(format!(
                        "gesture {:?}: rate not in 0.25..4",
                        g.gesture
                    )));
                }
            }
            gestures.push(CGesture {
                gesture: g.gesture,
                size: g.size.unwrap_or(self.size),
                anchors: anchors.map(CAnchor::from),
            });
        }
        let mut overrides = Vec::with_capacity(self.overrides.len());
        for o in &self.overrides {
            let (a, b) = (material(&o.a)? as u8, material(&o.b)? as u8);
            overrides.push((MatId(a), MatId(b), o.gesture));
        }
        Ok(CSounds {
            reaction_class: class(&self.reaction_class)?,
            ignition_class: class(&self.ignition_class)?,
            size: self.size,
            falling: self.falling,
            voice: self.voice,
            growth_impact_cdb: centibels(self.growth_impact_db),
            profiles,
            gestures,
            overrides,
            by_material,
            gain_table: (-600..=120)
                .map(|tenths| crate::db_to_milli(tenths as f32 / 10.0))
                .collect(),
        })
    }
}

fn centibels(db: f32) -> i32 {
    (db * 100.0).round() as i32
}

impl From<&Anchor> for CAnchor {
    fn from(a: &Anchor) -> CAnchor {
        CAnchor {
            clips: a
                .clips
                .iter()
                .map(|c| ClipSetting {
                    role: c.role,
                    rate: (c.rate * 1000.0).round() as u16,
                    gain_cdb: centibels(c.gain_db),
                    delay_ms: c.delay_ms,
                    length_ms: c.length_ms.unwrap_or(COMPLETE_MS),
                })
                .collect(),
            curve: a
                .target_loop
                .map(|(p, q)| Curve([(p.0, p.1 * 10), (q.0, q.1 * 10)])),
        }
    }
}

impl CSounds {
    pub fn reaction_class(&self) -> usize {
        usize::from(self.reaction_class)
    }

    /// Linear gain in per mille.
    pub fn gain(&self, cdb: i32) -> u16 {
        let i = (cdb / 10 + 600).clamp(0, self.gain_table.len() as i32 - 1);
        self.gain_table[i as usize]
    }

    /// The gesture and the profiles of a contact, or `None` for a contact with no composed sound.
    pub fn select(&self, c: &ContactStat) -> Option<Selection> {
        self.select_pair(c.class, c.verbs, c.a, c.b)
    }

    /// The `Pour` gesture of a liquid that lands, or `None` for a liquid with no such sounds.
    pub fn select_landing(&self, mat: MatId) -> Option<Selection> {
        let profile = (*self.by_material.get(usize::from(mat.0))?)?;
        let pour = self.profiles[usize::from(profile)].pour?;
        Some(Selection {
            gesture: Gesture::Pour,
            target: Some(pour),
            agent: Some(pour),
        })
    }

    fn select_pair(
        &self,
        class: SfxClass,
        verbs: ReactionVerbs,
        a: MatId,
        b: MatId,
    ) -> Option<Selection> {
        let profile = |m: MatId| self.by_material.get(usize::from(m.0)).copied().flatten();
        let (pa, pb) = (profile(a), profile(b));
        let with = |t: Temperature| {
            [pa, pb]
                .into_iter()
                .flatten()
                .find(|&p| self.profiles[usize::from(p)].temperature == t)
        };
        if class == self.ignition_class {
            // All fuels and all sources are one episode with the Fire burst.
            let burst = self.profiles.iter().position(|p| {
                p.temperature == Temperature::Hot && p.clips.iter().any(|c| c.1 == ClipRole::Burst)
            })?;
            return verbs.contains(ReactionVerb::Ignite).then_some(Selection {
                gesture: Gesture::Ignite,
                target: Some(burst as ProfileIx),
                agent: None,
            });
        }
        if class != self.reaction_class {
            return None;
        }
        if let Some(&(_, _, gesture)) = self
            .overrides
            .iter()
            .find(|&&(x, y, _)| (x, y) == (a, b) || (y, x) == (a, b))
        {
            return Some(Selection {
                gesture,
                target: None,
                agent: with(Temperature::Cold),
            });
        }
        let (hot, cold) = (with(Temperature::Hot), with(Temperature::Cold));
        let has = |v| verbs.contains(v);
        if has(ReactionVerb::Douse) {
            Some(Selection {
                gesture: Gesture::Douse,
                target: Some(hot?),
                agent: cold,
            })
        } else if has(ReactionVerb::Heat) && has(ReactionVerb::Chill) {
            Some(Selection {
                gesture: Gesture::Exchange,
                target: Some(hot?),
                agent: cold,
            })
        } else if has(ReactionVerb::Heat) {
            Some(Selection {
                gesture: Gesture::Melt,
                target: Some(cold?),
                agent: hot,
            })
        } else {
            None
        }
    }

    /// The size of a reaction, `0..=1000`, from its contacts in the window.
    pub fn size_of(&self, g: Gesture, count: u32) -> u16 {
        self.size_of_activity(g, log2_milli(count))
    }

    /// The activity of a reaction from its contacts in 8 frames: `1000 * log2` of the equivalent
    /// count in 30 frames. One contact and two contacts have the same activity.
    pub fn activity(&self, contacts: u32) -> u32 {
        log2_milli(contacts.max(2).saturating_mul(15) / 4)
    }

    /// The size, `0..=1000`, that agrees with an activity.
    pub fn size_of_activity(&self, g: Gesture, activity: u32) -> u16 {
        size_in(self.gesture(g).map_or(self.size, |g| g.size), activity)
    }

    /// The size, `0..=1000`, of a liquid that falls.
    pub fn size_of_falling(&self, activity: u32) -> u16 {
        size_in(self.falling, activity)
    }

    /// True for the profile of a reaction product, for example Steam. Its loop follows the
    /// activity of the reactions.
    pub fn is_product(&self, p: ProfileIx) -> bool {
        let clips = &self.profiles[usize::from(p)].clips;
        clips.iter().any(|c| c.1 == ClipRole::Quench)
    }

    /// True if `p` has a `Rush` loop.
    pub fn has_rush(&self, p: ProfileIx) -> bool {
        let clips = &self.profiles[usize::from(p)].clips;
        clips.iter().any(|c| c.1 == ClipRole::Rush)
    }

    fn gesture(&self, g: Gesture) -> Option<&CGesture> {
        self.gestures.iter().find(|h| h.gesture == g)
    }

    /// The clips of a gesture at `size`.
    pub fn clips_at(&self, g: Gesture, size: u16) -> Vec<ClipSetting> {
        let Some(g) = self.gesture(g) else {
            return Vec::new();
        };
        let (low, high, t) = segment(size);
        let (low, high) = (&g.anchors[low].clips, &g.anchors[high].clips);
        let mut out = Vec::new();
        for (i, c) in low.iter().enumerate() {
            let quiet = ClipSetting {
                gain_cdb: SILENT_CDB,
                ..*c
            };
            out.push(blend(
                *c,
                nth_of_role(high, c.role, rank(low, i)).unwrap_or(quiet),
                t,
            ));
        }
        for (i, c) in high.iter().enumerate() {
            if nth_of_role(low, c.role, rank(high, i)).is_none() {
                let quiet = ClipSetting {
                    gain_cdb: SILENT_CDB,
                    ..*c
                };
                out.push(blend(quiet, *c, t));
            }
        }
        out.retain(|c| c.gain_cdb > SILENT_CDB);
        out
    }

    /// The clips of an accent: the first part of the first clip of each role. An accent that makes
    /// the reaction `larger` adds an Impact clip.
    pub fn accent_clips(&self, g: Gesture, size: u16, larger: bool) -> Vec<ClipSetting> {
        let mut out: Vec<ClipSetting> = Vec::new();
        for c in self.clips_at(g, size) {
            if c.role != ClipRole::Impact && out.iter().all(|o| o.role != c.role) {
                // A large wave keeps the complete tail of its splash.
                let complete = larger && g == Gesture::Pour;
                out.push(ClipSetting {
                    length_ms: if complete {
                        c.length_ms
                    } else {
                        c.length_ms.min(ACCENT_MS)
                    },
                    ..c
                });
            }
        }
        // Only a large wave has an Impact clip. A reaction has one each time that it grows.
        let (at, change) = match g {
            Gesture::Pour => (size, 0),
            _ => (1000, self.growth_impact_cdb),
        };
        let impact = self
            .clips_at(g, at)
            .into_iter()
            .find(|c| larger && c.role == ClipRole::Impact);
        out.extend(impact.map(|c| ClipSetting {
            gain_cdb: c.gain_cdb + change,
            ..c
        }));
        out
    }

    /// The level curve of the target loop at `size`.
    pub fn curve_at(&self, g: Gesture, size: u16) -> Option<Curve> {
        let g = self.gesture(g)?;
        let (low, high, t) = segment(size);
        match (g.anchors[low].curve, g.anchors[high].curve) {
            (Some(p), Some(q)) => Some(Curve([0, 1].map(|i| {
                (
                    mix(p.0[i].0, q.0[i].0, t, 500),
                    mix(p.0[i].1, q.0[i].1, t, 500),
                )
            }))),
            (p, q) => p.or(q),
        }
    }

    /// A clip for `role`. `turn` selects one of several clips.
    pub fn clip(&self, s: Selection, role: ClipRole, turn: u32) -> Option<(&str, i32)> {
        let owner = match role {
            ClipRole::Loop | ClipRole::Flow | ClipRole::Rush | ClipRole::Burst => Some(s.target?),
            ClipRole::Splash | ClipRole::Crash | ClipRole::Drop => Some(s.agent?),
            ClipRole::Quench | ClipRole::Impact => None,
        };
        let clips: Vec<_> = match owner {
            Some(p) => self.profiles[usize::from(p)].clips.iter().collect(),
            None => self.profiles.iter().flat_map(|p| &p.clips).collect(),
        };
        let crash = clips.iter().any(|c| c.1 == ClipRole::Crash);
        let role = match role {
            ClipRole::Crash if !crash => ClipRole::Splash,
            role => role,
        };
        let of_role: Vec<_> = clips.into_iter().filter(|c| c.1 == role).collect();
        let c = of_role.get(turn as usize % of_role.len().max(1))?;
        Some((&c.0, c.2))
    }
}

fn size_in(range: SizeRange, activity: u32) -> u16 {
    let (lo, hi) = (log2_milli(range.first), log2_milli(range.full));
    let n = activity.clamp(lo, hi) - lo;
    (n * 1000 / (hi - lo)) as u16
}

/// The two anchors around `size` and the distance from the first, `0..=500`.
fn segment(size: u16) -> (usize, usize, u32) {
    if size < 500 {
        (0, 1, u32::from(size))
    } else {
        (1, 2, u32::from(size.min(1000) - 500))
    }
}

/// How many clips before `i` have the same role.
fn rank(clips: &[ClipSetting], i: usize) -> usize {
    clips[..i]
        .iter()
        .filter(|c| c.role == clips[i].role)
        .count()
}

fn nth_of_role(clips: &[ClipSetting], role: ClipRole, n: usize) -> Option<ClipSetting> {
    clips.iter().filter(|c| c.role == role).nth(n).copied()
}

fn blend(a: ClipSetting, b: ClipSetting, t: u32) -> ClipSetting {
    ClipSetting {
        role: a.role,
        rate: mix(a.rate, b.rate, t, 500),
        gain_cdb: mix_i32(a.gain_cdb, b.gain_cdb, t, 500),
        delay_ms: mix(a.delay_ms, b.delay_ms, t, 500),
        length_ms: mix(a.length_ms, b.length_ms, t, 500),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RON: &str = include_str!("../../../content/element-sounds.ron");

    fn shipped() -> (CSounds, sim::Tables) {
        let set = content::load(&content::builtin::files()).unwrap();
        let t = content::compile(&set).unwrap();
        let names: Vec<_> = t.materials.iter().map(|m| m.name.clone()).collect();
        let sounds = ElementSounds::from_ron(RON).unwrap();
        (sounds.compile(&t.sfx_classes, &names).unwrap(), t)
    }

    /// Each reaction of the two classes has a gesture. A new reaction with no gesture fails here.
    #[test]
    fn every_quench_and_fire_contact_has_a_gesture() {
        let (s, t) = shipped();
        let mut checked = 0;
        for (a, b) in (0..t.reactions.n).flat_map(|a| (0..t.reactions.n).map(move |b| (a, b))) {
            let (a, b) = (MatId(a), MatId(b));
            let Some(rule) = t.reactions.get(a, b) else {
                continue;
            };
            let Some(class) = rule.sfx else { continue };
            if class != s.reaction_class && class != s.ignition_class {
                continue;
            }
            let pair = (
                &t.materials[usize::from(a.0)].name,
                &t.materials[usize::from(b.0)].name,
            );
            let sel = s
                .select_pair(class, rule.verbs, a, b)
                .unwrap_or_else(|| panic!("{pair:?} has no gesture"));
            for size in [0, 500, 1000] {
                let clips = s.clips_at(sel.gesture, size);
                assert!(!clips.is_empty(), "{pair:?} is silent at size {size}");
                // Snow has no Burst clip. All other roles must have a clip.
                for c in clips.iter().filter(|c| c.role != ClipRole::Burst) {
                    assert!(
                        s.clip(sel, c.role, 0).is_some(),
                        "{pair:?}: no {:?} clip",
                        c.role
                    );
                }
            }
            checked += 1;
        }
        assert_eq!(checked, 34, "12 quench contacts and 22 fire contacts");
    }

    #[test]
    fn size_increases_with_the_count() {
        let (s, _) = shipped();
        assert_eq!(
            (s.size_of(Gesture::Douse, 0), s.size_of(Gesture::Douse, 2)),
            (0, 0)
        );
        assert_eq!(
            (
                s.size_of(Gesture::Douse, 600),
                s.size_of(Gesture::Douse, 1_000_000)
            ),
            (1000, 1000)
        );
        let sizes: Vec<_> = (2..=600).map(|n| s.size_of(Gesture::Douse, n)).collect();
        assert!(sizes.windows(2).all(|w| w[0] <= w[1]));
        assert!(
            (400..600).contains(&s.size_of(Gesture::Douse, 35)),
            "{}",
            s.size_of(Gesture::Douse, 35)
        );
    }

    #[test]
    fn anchors_keep_their_values_and_sizes_between_them_interpolate() {
        let (s, _) = shipped();
        let drip = s.clips_at(Gesture::Douse, 0);
        assert_eq!(drip.len(), 2);
        assert_eq!(
            (drip[0].rate, drip[0].gain_cdb, drip[0].length()),
            (1600, -1000, Some(140))
        );
        assert_eq!(s.clips_at(Gesture::Douse, 500).len(), 2);
        let flood = s.clips_at(Gesture::Douse, 1000);
        assert_eq!(flood.len(), 4);
        assert_eq!((flood[0].rate, flood[0].length()), (750, None));
        // The Impact clip of the flood anchor increases from -40 dB.
        let between = s.clips_at(Gesture::Douse, 750);
        let impact = between.iter().find(|c| c.role == ClipRole::Impact).unwrap();
        assert_eq!(impact.gain_cdb, (-4000 - 1100) / 2);
        assert_eq!(between[0].rate, 875);
    }

    #[test]
    fn the_curve_starts_at_full_level_and_holds_its_last_level() {
        let (s, _) = shipped();
        let c = s.curve_at(Gesture::Douse, 500).unwrap();
        assert_eq!(
            [0, 80, 160, 500, 9000].map(|ms| c.level(ms)),
            [1000, 550, 100, 0, 0]
        );
        assert!(s.curve_at(Gesture::Ignite, 500).is_none());
    }
}
