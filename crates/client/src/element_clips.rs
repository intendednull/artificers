//! The element sound clips of the native build. The browser loads `web/sfx/` with `audio.js`.
//!
//! `scripts/prepare_element_clips.py` writes the Ogg Vorbis files in `crates/client/assets/sfx/`
//! and the browser files from the same sources.

use audio::clip_player::ClipBank;
use bevy::audio::{AudioSource, Decodable, Source};

macro_rules! clip_files {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../assets/sfx/", $name, ".ogg")))),*]
    };
}

const FILES: &[(&str, &[u8])] = clip_files![
    "fire_loop",
    "fire_burst_1",
    "fire_burst_2",
    "splash_1",
    "splash_2",
    "wave_crash_1",
    "wave_crash_2",
    "water_flow",
    "water_rush",
    "water_drop_1",
    "water_drop_2",
    "oil_splash_1",
    "oil_splash_2",
    "oil_flow",
    "thick_splash_1",
    "thick_splash_2",
    "thick_flow",
    "ice_crackle_1",
    "ice_crackle_2",
    "lava_loop",
    "steam_loop",
    "steam_quench_1",
    "steam_quench_2",
    "steam_quench_3",
    "impact_1",
];

/// Decodes the clips in the sequence of `names`. The function uses one thread for some seconds or
/// less, thus do not call it on the main thread.
pub fn decode(names: &[String]) -> Result<ClipBank, String> {
    let mut rate = None;
    let mut clips = Vec::with_capacity(names.len());
    for name in names {
        let (_, bytes) = FILES
            .iter()
            .find(|(n, _)| n == name)
            .ok_or_else(|| format!("no file for `{name}`"))?;
        let decoder = AudioSource {
            bytes: (*bytes).into(),
        }
        .decoder();
        let clip_rate = decoder.sample_rate().get();
        if decoder.channels().get() != 1 || *rate.get_or_insert(clip_rate) != clip_rate {
            return Err(format!(
                "`{name}` is not mono, or its sample rate is different"
            ));
        }
        let length = stated_length(bytes).ok_or_else(|| format!("`{name}` is not an Ogg file"))?;
        let samples: Vec<f32> = decoder.take(length).collect();
        if samples.is_empty() {
            return Err(format!("`{name}` has no samples"));
        }
        clips.push(samples);
    }
    Ok(ClipBank::new(rate.unwrap_or(1), clips))
}

/// The number of samples from the last page of the Ogg file. The decoder does not remove the
/// padding at the end of a file that has only one page of audio.
fn stated_length(bytes: &[u8]) -> Option<usize> {
    let page = bytes.windows(4).rposition(|w| w == b"OggS")?;
    let position = bytes.get(page + 6..page + 14)?.try_into().ok()?;
    usize::try_from(u64::from_le_bytes(position)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two builds must play the same clips. A loop with a different length has a gap.
    #[test]
    fn native_clips_agree_with_the_browser_manifest() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../../web/sfx/manifest.json")).unwrap();
        let entries = manifest["clips"].as_object().unwrap();
        let text = content::builtin::files()
            .remove("element-sounds.ron")
            .unwrap();
        let sounds = audio::ElementSounds::from_ron(&text).unwrap();
        let names: Vec<String> = sounds.clip_names().iter().map(|n| (*n).into()).collect();
        assert_eq!(names.len(), FILES.len());
        assert_eq!(names.len(), entries.len());

        let bank = decode(&names).unwrap();
        for (name, clip) in names.iter().zip(bank.clips()) {
            let expected = entries[name]["duration_s"].as_f64().unwrap() * 48_000.0;
            assert!(
                (clip.len() as f64 - expected).abs() < 2.0,
                "{name}: {} samples, {expected} in the manifest",
                clip.len()
            );
            assert!(clip.iter().all(|s| s.is_finite()));
            if entries[name].get("loop_end_s").is_some() {
                let seam = (clip[0] - clip[clip.len() - 1]).abs();
                let step = clip.windows(2).map(|w| (w[1] - w[0]).abs());
                let largest = step.fold(0.0f32, f32::max);
                assert!(
                    seam <= largest,
                    "{name}: the step at the loop point is {seam}, the largest step is {largest}"
                );
            }
        }
    }
}
