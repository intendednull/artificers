//! Audio (tech §11.2, UA Part II): the `audio` crate's director, fed from the sim clock, the
//! camera and UI cues, driving a procedural WebAudio backend on the web. The native client stays
//! silent (commands are counted and dropped).
//!
//! Each frame, after the camera settles: every sim tick applied this frame goes to
//! [`AudioDirector::sim_tick`], queued [`AudioCue`]s to [`AudioDirector::cue`], settings changes
//! to [`AudioDirector::set_settings`], then [`AudioDirector::frame`] with the camera [`View`].
//! The commands go to the backend as one JSON batch.
//!
//! D2's UI view writes [`AudioCue`] (`Cue::Ui(patch)`, `Cue::Menu`) and [`AudioSettings`].
//!
//! The web backend lives in `audio.js` (wasm-bindgen local snippet). It synthesises the
//! `content/audio.ron` patches, creates the `AudioContext` on the first user gesture, and
//! exposes `window.__brimstroke_audio` for QA (live voices, recent commands, play counts).

use audio::{AudioBackend, AudioCommand, AudioDirector, Cue, DirectorConfig, Settings, View};
use bevy::prelude::*;
use sim::Phase;

use crate::camera::CameraRig;
#[cfg(not(target_arch = "wasm32"))]
use crate::config::Config;
use crate::game::{GameSet, SimClock, world_to_cell};
use crate::scene::{GameData, WorldSource};

/// A cue for the director from outside the sim (UI sounds, screen changes, match start).
#[derive(Message, Clone, Debug)]
pub struct AudioCue(pub Cue);

/// Audio settings (UA §3.9); write to change them.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioSettings(pub Settings);

#[derive(Resource)]
struct Director {
    director: AudioDirector,
    applied: Option<Settings>,
    started: bool,
    underground: bool,
    frames: u32,
    /// Real time not yet stepped, in seconds: the director's clock runs at 60 Hz of real time
    /// whatever the render rate.
    pending: f32,
    batch: Vec<AudioCommand>,
    backend: backend::Backend,
}

/// Camera centre this many cells below the surface counts as "deep underground" (UA §2.4).
const UNDERGROUND_CELLS: f32 = 48.0; // TUNE(neon)

/// Environment switch that forces native silent mode when set to anything non-empty and not `"0"`.
#[cfg(not(target_arch = "wasm32"))]
pub const NO_AUDIO_ENV: &str = "RUNEBREAK_NO_AUDIO";

/// Pure predicate for native silent mode (native-spec §3.1): `--no-audio`, `RUNEBREAK_NO_AUDIO`
/// (non-empty and not `"0"`), `--headless`, `--bench`, or a test build.
#[cfg(not(target_arch = "wasm32"))]
fn silent_mode_with(cfg: &Config, env_no_audio: Option<&std::ffi::OsStr>, is_test: bool) -> bool {
    is_test
        || cfg.no_audio
        || cfg.headless
        || cfg.bench
        || env_no_audio.is_some_and(|v| !v.is_empty() && v != std::ffi::OsStr::new("0"))
}

/// Returns `true` when the native client must stay silent and not add the audio output plugin
/// (native-spec §3.1, AGENTS rule 4).
#[cfg(not(target_arch = "wasm32"))]
pub fn silent_mode(cfg: &Config) -> bool {
    let env = std::env::var_os(NO_AUDIO_ENV);
    silent_mode_with(cfg, env.as_deref(), cfg!(test))
}

/// Native audio output plugin (native-spec §3.1, §3.2). Never added in silent mode so no OS audio
/// device is opened.
#[cfg(not(target_arch = "wasm32"))]
pub struct AudioOutputPlugin;

#[cfg(not(target_arch = "wasm32"))]
impl Plugin for AudioOutputPlugin {
    fn build(&self, _app: &mut App) {
        // Wired to `bevy_audio` + `audio::synth` in the backend commits.
    }
}

pub struct AudioPlugin;

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(not(target_arch = "wasm32"))]
        let silent = app.world().get_resource::<Config>().is_none_or(silent_mode);
        #[cfg(not(target_arch = "wasm32"))]
        if !silent {
            app.add_plugins(AudioOutputPlugin);
        }

        let data = app.world().resource::<GameData>();
        let text = content::builtin::files()
            .remove("audio.ron")
            .unwrap_or_default();
        let config = DirectorConfig::from_audio_ron(&text)
            .unwrap_or_else(|e| panic!("built-in audio.ron is broken: {e}"));
        let director = AudioDirector::new(&config, &data.tables.sfx_classes)
            .unwrap_or_else(|e| panic!("built-in audio.ron is broken: {e}"));
        backend::init(&data.present.audio, &footstep_tones(&data.tables));
        app.add_message::<AudioCue>()
            .init_resource::<AudioSettings>()
            .insert_resource(Director {
                director,
                applied: None,
                started: false,
                underground: false,
                frames: 0,
                pending: 0.0,
                batch: Vec::new(),
                backend: backend::Backend::default(),
            })
            .add_systems(Update, drive.after(GameSet::Camera));
    }
}

fn drive(
    mut dir: ResMut<Director>,
    clock: Res<SimClock>,
    source: Res<WorldSource>,
    rig: Option<Res<CameraRig>>,
    settings: Res<AudioSettings>,
    time: Res<Time<Real>>,
    mut cues: MessageReader<AudioCue>,
) {
    let t0 = bevy::platform::time::Instant::now();
    let dir = &mut *dir;
    if !dir.started {
        dir.started = true;
        let cue = match &*source {
            WorldSource::Sim { .. } => Cue::MatchStarted {
                // Local scenes are hot-seat: any win plays the victory chord.
                local_team: None,
                retreat_ticks: sim::PhaseTicks::default().retreat,
            },
            WorldSource::Synthetic { .. } | WorldSource::Match(_) => Cue::Menu,
        };
        dir.director.cue(&cue);
    }
    if dir.applied != Some(settings.0) {
        dir.applied = Some(settings.0);
        dir.director.set_settings(settings.0);
    }
    for (stats, events) in &clock.frame_ticks {
        dir.director.sim_tick(stats, events);
    }
    for AudioCue(cue) in cues.read() {
        dir.director.cue(cue);
    }

    let size = source.size();
    let view = match rig {
        Some(rig) if rig.ppc > 0.0 => {
            let c = world_to_cell(rig.center, size);
            if dir.frames.is_multiple_of(15) {
                dir.underground = underground(&source, c);
            }
            View {
                x: c.x as i32,
                width: (rig.view.x / rig.ppc).clamp(0.0, f32::from(u16::MAX)) as u16,
                underground: dir.underground,
            }
        }
        _ => View::default(),
    };
    // Step the director's 60 Hz clock by real time (caps, gaps, ducking and fades are in
    // frames), at most 8 steps per render frame like the sim clock.
    dir.pending = (dir.pending + time.delta_secs()).min(8.0 / crate::game::TICK_HZ);
    while dir.pending >= 1.0 / crate::game::TICK_HZ {
        dir.pending -= 1.0 / crate::game::TICK_HZ;
        dir.frames = dir.frames.wrapping_add(1);
        dir.director.frame(view);
    }

    dir.batch.clear();
    let mut batch = std::mem::take(&mut dir.batch);
    dir.director.drain(&mut Collect(&mut batch));
    if !batch.is_empty() {
        dir.backend.apply_batch(&batch);
    }
    dir.batch = batch;
    dir.backend.stat(t0.elapsed().as_micros() as u32);
}

struct Collect<'a>(&'a mut Vec<AudioCommand>);

impl AudioBackend for Collect<'_> {
    fn apply(&mut self, cmd: &AudioCommand) {
        self.0.push(cmd.clone());
    }
}

/// Is the camera centre well below the first solid or powder cell of its column?
fn underground(source: &WorldSource, c: Vec2) -> bool {
    let (w, h) = source.size();
    let (x, y) = (c.x.floor(), c.y.floor());
    if x < 0.0 || y < 0.0 || x >= f32::from(w) || y >= f32::from(h) {
        return false;
    }
    let WorldSource::Sim { sim, .. } = source else {
        return false;
    };
    let tables = sim.tables();
    let cells = source.cells();
    let col = x as usize;
    let surface = (0..usize::from(h)).find(|&row| {
        let m = cells[row * usize::from(w) + col].mat;
        tables
            .mat(m)
            .is_some_and(|p| matches!(p.phase, Phase::Solid | Phase::Powder))
    });
    surface.is_some_and(|s| y - s as f32 > UNDERGROUND_CELLS)
}

/// Footstep retuning per `MatId`: `(band-pass Hz, gain multiplier)`; `(0, 0)` = silent
/// (UA §2.3: wet stone, hollow wood, crunch, splash). TUNE(neon).
fn footstep_tones(tables: &sim::Tables) -> Vec<(f32, f32)> {
    tables
        .materials
        .iter()
        .map(|m| {
            let name = m.name.to_ascii_lowercase();
            match m.phase {
                _ if name.contains("wood") || name.contains("shroom") => (600.0, 1.2),
                _ if name.contains("ice") || name.contains("crystal") || name.contains("glass") => {
                    (3200.0, 0.9)
                }
                _ if name.contains("metal") => (2400.0, 1.0),
                Phase::Solid => (1400.0, 1.0),
                Phase::Powder => (2600.0, 1.1),
                Phase::Liquid => (500.0, 1.6),
                Phase::Gas | Phase::Energy => (0.0, 0.0),
            }
        })
        .collect()
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use audio::AudioCommand;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(module = "/src/audio.js")]
    extern "C" {
        fn audio_init(patches: &str, tones: &str);
        fn audio_apply(commands: &str);
        fn audio_stat(rust_us: u32);
    }

    pub fn init(patches: &content::present::AudioPatches, tones: &[(f32, f32)]) {
        let p = serde_json::to_string(&patches.patches).unwrap_or_else(|_| "[]".into());
        let t = serde_json::to_string(tones).unwrap_or_else(|_| "[]".into());
        audio_init(&p, &t);
    }

    #[derive(Default)]
    pub struct Backend;

    impl Backend {
        pub fn apply_batch(&mut self, batch: &[AudioCommand]) {
            if let Ok(json) = serde_json::to_string(batch) {
                audio_apply(&json);
            }
        }

        /// Time spent in the director system this frame (QA readout).
        pub fn stat(&mut self, rust_us: u32) {
            audio_stat(rust_us);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    use audio::AudioCommand;

    /// The native client is silent (tech §11.2): commands are counted and dropped.
    pub fn init(_: &content::present::AudioPatches, _: &[(f32, f32)]) {}

    #[derive(Default)]
    pub struct Backend {
        pub commands: u64,
    }

    impl Backend {
        pub fn apply_batch(&mut self, batch: &[AudioCommand]) {
            self.commands += batch.len() as u64;
        }

        pub fn stat(&mut self, _rust_us: u32) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_director_builds_and_footsteps_follow_material() {
        let data = GameData::load().unwrap();
        let text = content::builtin::files().remove("audio.ron").unwrap();
        let cfg = DirectorConfig::from_audio_ron(&text).unwrap();
        AudioDirector::new(&cfg, &data.tables.sfx_classes).unwrap();

        let tones = footstep_tones(&data.tables);
        assert_eq!(tones.len(), data.tables.materials.len());
        let tone = |name: &str| tones[usize::from(data.mat(name).0)];
        assert_eq!(tone("Air"), (0.0, 0.0), "no footstep on air");
        assert!(
            tone("Water").0 < tone("Stone").0,
            "splash is lower than a stone tap"
        );
        assert!(
            tone("Wood").0 < tone("Stone").0,
            "hollow wood is lower than stone"
        );
        assert!(tones.iter().all(|&(hz, g)| hz >= 0.0 && g >= 0.0));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn silent_mode_triggers_on_all_safety_switches() {
        use std::ffi::OsStr;

        let base = Config::defaults();
        assert!(!silent_mode_with(&base, None, false));
        assert!(!silent_mode_with(&base, Some(OsStr::new("")), false));
        assert!(!silent_mode_with(&base, Some(OsStr::new("0")), false));

        // Env switch: any non-empty value other than "0".
        assert!(silent_mode_with(&base, Some(OsStr::new("1")), false));
        assert!(silent_mode_with(&base, Some(OsStr::new("true")), false));
        assert!(silent_mode_with(&base, Some(OsStr::new("yes")), false));

        // --no-audio, --headless, --bench, and test build.
        assert!(silent_mode_with(
            &Config {
                no_audio: true,
                ..base.clone()
            },
            None,
            false
        ));
        assert!(silent_mode_with(
            &Config {
                headless: true,
                ..base.clone()
            },
            None,
            false
        ));
        assert!(silent_mode_with(
            &Config {
                bench: true,
                ..base.clone()
            },
            None,
            false
        ));
        assert!(silent_mode_with(&base, None, true));

        // In a test build, `silent_mode` is always true regardless of flags or env.
        assert!(silent_mode(&base));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn silent_mode_adds_no_audio_output_plugin() {
        for cfg in [
            Config::defaults(),
            Config {
                no_audio: true,
                ..Config::defaults()
            },
            Config {
                headless: true,
                ..Config::defaults()
            },
            Config {
                bench: true,
                ..Config::defaults()
            },
        ] {
            let mut app = App::new();
            app.insert_resource(cfg)
                .insert_resource(GameData::load().unwrap())
                .add_plugins(AudioPlugin);
            assert!(
                !app.is_plugin_added::<AudioOutputPlugin>(),
                "silent mode must not add AudioOutputPlugin"
            );
            assert!(
                app.world().contains_resource::<Director>(),
                "director still runs in silent mode"
            );
        }
    }
}
