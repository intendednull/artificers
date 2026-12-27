//! Audio (tech §11.2, UA Part II, native-spec §3): the `audio` crate's director, fed from the
//! sim clock, the camera and UI cues, driving WebAudio (`audio.js`) on the web and `audio::synth`
//! through `bevy_audio` on native builds (or staying silent with no audio output plugin added in
//! silent mode).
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
//! exposes `window.__artificers_audio` for QA (live voices, recent commands, play counts).

use audio::{
    AudioBackend, AudioCommand, AudioDirector, Cue, DirectorConfig, ElementSounds, Settings, View,
};
use bevy::prelude::*;
use sim::Phase;

use crate::camera::CameraRig;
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
    practice: bool,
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
pub const NO_AUDIO_ENV: &str = "ARTIFICERS_NO_AUDIO";

/// Pure predicate for native silent mode (native-spec §3.1): `--no-audio`, `ARTIFICERS_NO_AUDIO`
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
    fn build(&self, app: &mut App) {
        use bevy::audio::AddAudioSource;
        app.add_plugins(bevy::audio::AudioPlugin::default())
            .add_audio_source::<backend::SynthStream>()
            .add_systems(Startup, backend::start_stream);
    }
}

pub struct AudioPlugin;

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        let data = app.world().resource::<GameData>();
        let text = content::builtin::files()
            .remove("audio.ron")
            .unwrap_or_default();
        let config = DirectorConfig::from_audio_ron(&text)
            .unwrap_or_else(|e| panic!("built-in audio.ron is broken: {e}"));
        let mut director = AudioDirector::new(&config, &data.tables.sfx_classes)
            .unwrap_or_else(|e| panic!("built-in audio.ron is broken: {e}"));
        let sounds = element_sounds();
        let materials: Vec<&str> = data.tables.materials.iter().map(|m| &*m.name).collect();
        director
            .set_element_sounds(&sounds, &data.tables.sfx_classes, &materials)
            .unwrap_or_else(|e| panic!("built-in element-sounds.ron is broken: {e}"));
        let tones = footstep_tones(&data.tables);

        #[cfg(target_arch = "wasm32")]
        let audio_backend = {
            backend::init(&data.present.audio, &tones, &sounds.clip_names());
            backend::Backend
        };

        #[cfg(not(target_arch = "wasm32"))]
        let audio_backend = {
            let silent = app.world().get_resource::<Config>().is_none_or(silent_mode);
            if silent {
                backend::Backend::null()
            } else {
                let (audio_backend, pending) =
                    backend::init_live(&data.present.audio, &tones, &sounds.clip_names());
                app.insert_resource(pending).add_plugins(AudioOutputPlugin);
                audio_backend
            }
        };
        director.set_streamed_music(backend::streamed_music_active());
        app.add_message::<AudioCue>()
            .init_resource::<AudioSettings>()
            .insert_resource(Director {
                director,
                applied: None,
                started: false,
                underground: false,
                practice: false,
                frames: 0,
                pending: 0.0,
                batch: Vec::new(),
                backend: audio_backend,
            })
            .add_systems(Update, drive.after(GameSet::Camera));
    }
}

/// The shipped `content/element-sounds.ron`.
fn element_sounds() -> ElementSounds {
    let text = content::builtin::files()
        .remove("element-sounds.ron")
        .unwrap_or_default();
    ElementSounds::from_ron(&text)
        .unwrap_or_else(|e| panic!("built-in element-sounds.ron is broken: {e}"))
}

/// Returns `true` only when the player is actively in an unpaused match or Trial Lab
/// (`Screen::Match { .. }`, no modal open such as Pause/Settings/Post-Match, and a live
/// `WorldSource::Match` is active). Keeps the Title screen's live attract arena, menus,
/// editors, Post-Match screen, and background/paused Trial Lab completely silent of sim SFX.
fn sim_audio_active_for(
    screen: ui::model::Screen,
    modals: &[ui::model::Modal],
    is_match_world: bool,
) -> bool {
    if !modals.is_empty() || !is_match_world {
        return false;
    }
    match screen {
        ui::model::Screen::Match { .. } => true,
        ui::model::Screen::Replay => crate::replay::is_audio_playing(),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut dir: ResMut<Director>,
    cfg: Option<Res<Config>>,
    clock: Res<SimClock>,
    source: Res<WorldSource>,
    rig: Option<Res<CameraRig>>,
    settings: Res<AudioSettings>,
    time: Res<Time<Real>>,
    mut cues: MessageReader<AudioCue>,
    discharge: Option<Res<crate::spell_fx::discharge::Discharges>>,
) {
    let t0 = bevy::platform::time::Instant::now();
    let dir = &mut *dir;
    dir.director
        .set_streamed_music(backend::streamed_music_active());
    dir.director.set_clips_ready(dir.backend.clips_ready());
    let frame_cues: Vec<Cue> = cues.read().map(|AudioCue(c)| c.clone()).collect();
    if !dir.started {
        dir.started = true;
        // Start music immediately on launch (no gesture gate on native or web). If the UI
        // already queued a screen music cue (e.g. `Cue::Menu` on the title screen over the live
        // background arena sim), honor it directly so we never emit a transient `Match` slot
        // before `Menu` and discard the preloaded menu track.
        let has_music_cue = frame_cues
            .iter()
            .any(|c| !matches!(c, Cue::Ui(_) | Cue::MusicIntensity(_)));
        if !has_music_cue {
            let cue = match &*source {
                WorldSource::Sim { .. } => Cue::MatchStarted {
                    // Local scenes are hot-seat: any win plays the victory chord.
                    local_team: None,
                    retreat_ticks: sim::PhaseTicks::default().retreat,
                    map: None,
                },
                WorldSource::Synthetic { .. } | WorldSource::Match(_) => Cue::Menu,
            };
            dir.director.cue(&cue);
        }
    }
    if dir.applied != Some(settings.0) {
        dir.applied = Some(settings.0);
        dir.director.set_settings(settings.0);
    }
    let (sim_active, practice) = if cfg.as_deref().is_some_and(|c| c.headless || c.bench) {
        (true, false)
    } else {
        let is_match_world = matches!(&*source, WorldSource::Match(_));
        crate::ui_view::core::with(|c| {
            let model = &c.shell.model;
            let screen = model.screen();
            let lab_sounds = c.hub.active
                && (c.hub.moved || c.hub.casts > 0)
                && screen == ui::model::Screen::Title
                && model.modals().is_empty();
            (
                lab_sounds || sim_audio_active_for(screen, model.modals(), is_match_world),
                matches!(screen, ui::model::Screen::Match { sandbox: true }),
            )
        })
    };
    if dir.practice != practice {
        dir.practice = practice;
        #[cfg(target_arch = "wasm32")]
        backend::audio_practice(practice);
    }
    dir.director.set_sim_active(sim_active);
    for cue in &frame_cues {
        dir.director.cue(cue);
    }
    if let Some(at) = discharge.and_then(|d| d.sound) {
        dir.director.cloud_discharge(at);
    }
    for (stats, events) in &clock.frame_ticks {
        dir.director.sim_tick(stats, events);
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
                y: c.y as i32,
                width: (rig.view.x / rig.ppc).clamp(0.0, f32::from(u16::MAX)) as u16,
                height: (rig.view.y / rig.ppc).clamp(0.0, f32::from(u16::MAX)) as u16,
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
        fn audio_init(patches: &str, tones: &str, clip_names: &str);
        fn audio_apply(commands: &str);
        fn audio_stat(rust_us: u32);
        fn audio_streamed_active() -> bool;
        fn audio_clips_ready() -> bool;
        pub fn audio_practice(active: bool);
    }

    pub fn init(
        patches: &content::present::AudioPatches,
        tones: &[(f32, f32)],
        clip_names: &[&str],
    ) {
        let p = serde_json::to_string(&patches.patches).unwrap_or_else(|_| "[]".into());
        let t = serde_json::to_string(tones).unwrap_or_else(|_| "[]".into());
        let c = serde_json::to_string(clip_names).unwrap_or_else(|_| "[]".into());
        audio_init(&p, &t, &c);
    }

    pub fn streamed_music_active() -> bool {
        audio_streamed_active()
    }

    #[derive(Default)]
    pub struct Backend;

    impl Backend {
        pub fn apply_batch(&mut self, batch: &[AudioCommand]) {
            if let Ok(json) = serde_json::to_string(batch) {
                audio_apply(&json);
            }
        }

        pub fn clips_ready(&self) -> bool {
            audio_clips_ready()
        }

        /// Time spent in the director system this frame (QA readout).
        pub fn stat(&mut self, rust_us: u32) {
            audio_stat(rust_us);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    use std::num::NonZero;
    use std::sync::Mutex;
    use std::time::Duration;

    use audio::AudioCommand;
    use audio::clip_player::ClipStore;
    use audio::synth::{
        CommandReceiver, CommandSender, DEFAULT_QUEUE_CAPACITY, PatchTable, Synth, command_queue,
    };
    use bevy::audio::{ChannelCount, Decodable, Sample, SampleRate, Source};
    use bevy::prelude::*;

    pub const NATIVE_SAMPLE_RATE: u32 = 48_000;
    /// Interleaved stereo render chunk (256 frames = 5.3 ms at 48 kHz).
    const BLOCK_FRAMES: usize = 256;

    /// Native builds have no streamed ACE soundtrack (Music-1 is web-only): the procedural score
    /// is the native music, so ambience/score suppression stays off and the menu score starts on
    /// frame 1 with no gesture gate (operator, 2026-12-12; speaker safety via silent mode).
    pub fn streamed_music_active() -> bool {
        false
    }

    /// Custom Bevy audio asset wrapping the single synth stream.
    #[derive(Asset, TypePath)]
    pub struct SynthStream {
        decoder: Mutex<Option<SynthDecoder>>,
    }

    #[cfg(test)]
    impl SynthStream {
        pub fn from_pending_for_test(pending: &PendingSynth) -> Self {
            Self {
                decoder: Mutex::new(pending.0.lock().ok().and_then(|mut g| g.take())),
            }
        }
    }

    impl Decodable for SynthStream {
        type Decoder = SynthDecoder;

        fn decoder(&self) -> Self::Decoder {
            self.decoder
                .lock()
                .ok()
                .and_then(|mut g| g.take())
                .unwrap_or_else(SynthDecoder::empty)
        }
    }

    struct DecoderInner {
        synth: Synth,
        rx: CommandReceiver,
        buf: [f32; BLOCK_FRAMES * 2],
        pos: usize,
    }

    /// Audio-thread sample iterator. Never locks, allocates, or panics inside [`Iterator::next`].
    pub struct SynthDecoder {
        inner: Option<Box<DecoderInner>>,
    }

    impl SynthDecoder {
        pub fn new(synth: Synth, rx: CommandReceiver) -> Self {
            Self {
                inner: Some(Box::new(DecoderInner {
                    synth,
                    rx,
                    buf: [0.0; BLOCK_FRAMES * 2],
                    pos: BLOCK_FRAMES * 2,
                })),
            }
        }

        fn empty() -> Self {
            Self { inner: None }
        }
    }

    impl Iterator for SynthDecoder {
        type Item = Sample;

        fn next(&mut self) -> Option<Self::Item> {
            let inner = self.inner.as_mut()?;
            if inner.pos >= inner.buf.len() {
                while let Some(cmd) = inner.rx.pop() {
                    inner.synth.apply(&cmd);
                }
                inner.synth.render(&mut inner.buf);
                inner.pos = 0;
            }
            let sample = inner.buf[inner.pos];
            inner.pos += 1;
            Some(sample)
        }
    }

    impl Source for SynthDecoder {
        fn current_span_len(&self) -> Option<usize> {
            None
        }

        fn channels(&self) -> ChannelCount {
            NonZero::new(2).expect("stereo channel count is non-zero")
        }

        fn sample_rate(&self) -> SampleRate {
            NonZero::new(NATIVE_SAMPLE_RATE).expect("sample rate is non-zero")
        }

        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    /// Transfers the newly built [`SynthDecoder`] into the `Assets<SynthStream>` store at Startup.
    #[derive(Resource)]
    pub struct PendingSynth(Mutex<Option<SynthDecoder>>);

    pub fn start_stream(
        mut commands: Commands,
        mut streams: ResMut<Assets<SynthStream>>,
        pending: Option<Res<PendingSynth>>,
    ) {
        let Some(pending) = pending else {
            return;
        };
        let Some(decoder) = pending.0.lock().ok().and_then(|mut g| g.take()) else {
            return;
        };
        let handle = streams.add(SynthStream {
            decoder: Mutex::new(Some(decoder)),
        });
        commands.spawn((AudioPlayer(handle), PlaybackSettings::ONCE));
    }

    pub fn init_live(
        patches: &content::present::AudioPatches,
        tones: &[(f32, f32)],
        clip_names: &[&str],
    ) -> (Backend, PendingSynth) {
        let table = PatchTable::from_patches(patches).with_clips(clip_names);
        let (tx, rx) = command_queue(DEFAULT_QUEUE_CAPACITY);
        let synth = Synth::new(patches, tones, NATIVE_SAMPLE_RATE);
        let clips = synth.clip_store();
        let store = clips.clone();
        let names: Vec<String> = clip_names.iter().map(|n| (*n).into()).collect();
        let decoder = std::thread::Builder::new()
            .name("clip-decoder".into())
            .spawn(move || match crate::element_clips::decode(&names) {
                Ok(bank) => {
                    let _ = store.set(bank);
                }
                Err(e) => warn!("element sound clips: {e}"),
            });
        if let Err(e) = decoder {
            warn!("element sound clips: no decoder thread: {e}");
        }
        (
            Backend::Live {
                table,
                tx,
                clips,
                commands: 0,
            },
            PendingSynth(Mutex::new(Some(SynthDecoder::new(synth, rx)))),
        )
    }

    pub enum Backend {
        /// Silent mode (native-spec §3.1): commands are counted and dropped; no device opened.
        Null { commands: u64 },
        /// Live native synth: patch names resolved on the main thread, pushed over bounded queue.
        Live {
            table: PatchTable,
            tx: CommandSender,
            clips: ClipStore,
            commands: u64,
        },
    }

    impl Backend {
        pub fn null() -> Self {
            Self::Null { commands: 0 }
        }

        pub fn apply_batch(&mut self, batch: &[AudioCommand]) {
            match self {
                Self::Null { commands } => {
                    *commands += batch.len() as u64;
                }
                Self::Live {
                    table,
                    tx,
                    commands,
                    ..
                } => {
                    *commands += batch.len() as u64;
                    for cmd in batch {
                        table.translate_each(cmd, |resolved| {
                            let _ = tx.push(resolved);
                        });
                    }
                }
            }
        }

        /// True after the decoder thread completes. The synthesized patches play before that.
        pub fn clips_ready(&self) -> bool {
            matches!(self, Self::Live { clips, .. } if clips.get().is_some())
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
                !app.is_plugin_added::<bevy::audio::AudioPlugin>(),
                "silent mode must not add bevy::audio::AudioPlugin"
            );
            assert!(
                app.world().contains_resource::<Director>(),
                "director still runs in silent mode"
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_synth_decoder_streams_queued_commands_without_device() {
        use bevy::audio::Source;

        let data = GameData::load().unwrap();
        let tones = footstep_tones(&data.tables);
        let (mut audio_backend, pending) = backend::init_live(&data.present.audio, &tones, &[]);
        let mut decoder = {
            // Take the decoder directly without touching any OS audio device.
            let stream = backend::SynthStream::from_pending_for_test(&pending);
            bevy::audio::Decodable::decoder(&stream)
        };
        assert_eq!(decoder.channels().get(), 2);
        assert_eq!(decoder.sample_rate().get(), backend::NATIVE_SAMPLE_RATE);

        audio_backend.apply_batch(&[AudioCommand::Play {
            voice: audio::VoiceId(1),
            patch: "ui_click".into(),
            bus: audio::Bus::Sfx,
            gain: 1000,
            pan: 0,
            looping: false,
            variant: None,
            semitones: 0,
        }]);

        let samples: Vec<f32> = decoder.by_ref().take(4096).collect();
        assert_eq!(samples.len(), 4096);
        assert!(samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        assert!(
            samples.iter().any(|s| s.abs() > 1e-3),
            "queued patch should render audible samples"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_backend_decodes_and_plays_the_element_clips() {
        let data = GameData::load().unwrap();
        let sounds = element_sounds();
        let names = sounds.clip_names();
        let (mut audio_backend, pending) = backend::init_live(&data.present.audio, &[], &names);
        let stream = backend::SynthStream::from_pending_for_test(&pending);
        let mut decoder = bevy::audio::Decodable::decoder(&stream);

        let start = std::time::Instant::now();
        while !audio_backend.clips_ready() {
            assert!(
                start.elapsed().as_secs() < 60,
                "the clips are not ready after 60 s"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let peak = |samples: Vec<f32>| {
            assert!(samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
            samples.iter().fold(0.0f32, |p, s| p.max(s.abs()))
        };
        for (i, name) in names.iter().enumerate() {
            let voice = audio::VoiceId(100 + i as u32);
            audio_backend.apply_batch(&[AudioCommand::PlayClips {
                voice,
                bus: audio::Bus::Sfx,
                gain: 1000,
                pan: 0,
                looping: false,
                clips: vec![audio::ClipStart {
                    clip: (*name).into(),
                    delay_ms: 0,
                    rate: 1000,
                    gain: 1000,
                    length_ms: None,
                    fade_out_ms: 0,
                }],
            }]);
            assert!(
                peak(decoder.by_ref().take(48_000).collect()) > 0.01,
                "{name} is silent"
            );
            audio_backend.apply_batch(&[AudioCommand::Stop { voice }]);
            let _ = decoder.by_ref().take(9_600).count();
        }
    }

    #[test]
    fn sim_audio_gating_silences_menus_title_backdrop_modals_and_post_match() {
        use ui::model::{Modal, Screen};

        // Active match & active Trial Lab with a live match world and no modal -> active.
        assert!(sim_audio_active_for(
            Screen::Match { sandbox: false },
            &[],
            true
        ));
        assert!(sim_audio_active_for(
            Screen::Match { sandbox: true },
            &[],
            true
        ));

        // Title backdrop, lobby, and all editors -> strictly silent even if a sim runs.
        for screen in [
            Screen::Title,
            Screen::LobbyRoom,
            Screen::Spellcraft,
            Screen::WorldCanvas,
            Screen::PixelWardrobe,
        ] {
            assert!(!sim_audio_active_for(screen, &[], true), "{screen:?}");
            assert!(!sim_audio_active_for(screen, &[], false), "{screen:?}");
        }

        // Stub/attract world behind Match HUD -> silent.
        assert!(!sim_audio_active_for(
            Screen::Match { sandbox: false },
            &[],
            false
        ));
        assert!(!sim_audio_active_for(
            Screen::Match { sandbox: true },
            &[],
            false
        ));

        // Any modal over Match or Trial Lab (PostMatch, Pause, Settings, ConfirmForfeit) -> silent.
        for modal in [
            Modal::PostMatch,
            Modal::Pause,
            Modal::Settings,
            Modal::ConfirmForfeit,
        ] {
            assert!(
                !sim_audio_active_for(Screen::Match { sandbox: false }, &[modal], true),
                "{modal:?}"
            );
            assert!(
                !sim_audio_active_for(Screen::Match { sandbox: true }, &[modal], true),
                "{modal:?}"
            );
        }
    }
}
