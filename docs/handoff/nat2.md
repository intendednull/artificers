# Handoff: Nat-2 native audio (branch `nat2`)

Implementer: Nat-2 (Gemini 4 Neon). Spec: `docs/handoff/native-spec.md` §3, `docs/ui-and-audio-spec.md` Part II, `docs/tech-architecture.md` §1 & §11.2.
Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

## Architecture

```text
SimClock.frame_ticks ─┐                                            ┌─ wasm32: audio.js (WebAudio, untouched)
AudioCue messages ────┼─► client::audio::drive ─► AudioDirector ──┤
AudioSettings ────────┤   (after GameSet::Camera)                  ├─ native silent: Backend::Null (no output plugin)
CameraRig → View ─────┘                                            └─ native live: PatchTable ─► bounded SPSC queue
                                                                                   ─► audio::synth::Synth
                                                                                   ─► bevy_audio (rodio / cpal)
```

### 1. Speaker safety (`native-spec` §3.1, AGENTS rule 4)

- Both flake dev shells (`default` and `headless` in `flake.nix`) and `scripts/ci.sh` export `ARTIFICERS_NO_AUDIO=1`.
- Native silent mode (`crates/client/src/audio.rs`: `silent_mode`) is selected by any of:
  - `--no-audio` (`Config::no_audio` in `crates/client/src/config.rs`),
  - `ARTIFICERS_NO_AUDIO` set to any non-empty value other than `"0"`,
  - `--headless`,
  - `--bench`,
  - a test build (`cfg!(test)`).
- `crates/client/src/camera.rs` (`add_platform_plugins`) disables `bevy::audio::AudioPlugin` on `DefaultPlugins` unconditionally on native targets so `DefaultPlugins` never opens an OS audio device implicitly.
- `crates/client/src/audio.rs` (`AudioPlugin`) adds `AudioOutputPlugin` (which adds `bevy::audio::AudioPlugin::default()` and registers the synth stream) **only when not in silent mode**. In silent mode, neither `AudioOutputPlugin` nor `bevy::audio::AudioPlugin` is added; the director still runs and `Backend::Null` counts commands.
- A machine with no audio device runs silently and logs one `warn!("No audio device found.")` line via `bevy_audio`'s `AudioOutput` initialization; queued commands drop and count cleanly once the bounded queue fills.

### 2. Dependencies and WASM size (`native-spec` §3.2, §3.3)

Standalone contract commit adds:
- `crates/client/Cargo.toml`: Bevy features `bevy_audio` and `vorbis` under `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]` (native targets only).
- `crates/audio/Cargo.toml`: `content.workspace = true` (`audio → content`).
- `scripts/check-deps.sh` and `docs/tech-architecture.md` §1 updated to match (`audio` moves to layer 2 alongside `agent` and `net`).

New and newly enabled packages in `Cargo.lock` (all permissive licenses):
- `lewton 0.10.2` — `MIT OR Apache-2.0` (new, OGG Vorbis decoder for native music files per §3.3)
- `ogg 0.8.0` — `BSD-3-Clause` (new, OGG container demuxer for `lewton`)
- `bevy_audio 0.20.1` — `MIT OR Apache-2.0` (already in `Cargo.lock`, enabled on native `client`)
- `rodio 0.22.2` — `MIT OR Apache-2.0` (already in `Cargo.lock`)
- `cpal 0.17.3` — `Apache-2.0` (already in `Cargo.lock`)

WASM isolation check:
- `cargo tree -p client --target wasm32-unknown-unknown -e normal` contains zero `bevy_audio`, `rodio`, `cpal`, `lewton`, or `ogg` edges.
- `trunk build` debug `.wasm` size: `116,975,854` B before contract commit → `116,973,376` B after contract commit (`116,902,516` B after full Nat-2; zero WASM growth).

Note on `web-audio-api`: not adopted. The hand-written `audio::synth` mirrors `audio.js` directly in ~800 lines of safe Rust with zero new external dependencies beyond Bevy's own `bevy_audio` + `vorbis`, deterministic rendering, and strict no-alloc/no-lock/no-panic audio-thread guarantees.

### 3. Procedural synth (`crates/audio/src/synth.rs`)

- Public API:
  - `Synth::new(patches: &content::present::AudioPatches, tones: &[(f32, f32)], sample_rate: u32) -> Synth`
  - `Synth::apply(&mut self, cmd: &SynthCommand)`
  - `Synth::render(&mut self, out: &mut [f32])` (interleaved stereo, finite, bounded to `[-1.0, 1.0]`)
  - `PatchTable` (`from_patches`, `resolve`, `translate`) resolves patch names to `PatchId(u16)` on the main thread so no `String` crosses to the audio thread.
  - `command_queue(capacity)` builds a wait-free, allocation-free, `#![forbid(unsafe_code)]` bounded SPSC ring buffer (`CommandSender` / `CommandReceiver`) backed by `[AtomicU64; 2]` slots; a full queue drops the command and increments `dropped()`.
- DSP parity with `crates/client/src/audio.js`:
  - Sources: `Osc` (Sine, Triangle, PolyBLEP Saw & Square), precomputed 2 s deterministic `Noise` (White, Pink, Brown), `Partials`, `Fm`, and per-rate 2 s stochastic `Clicks` buffers.
  - Exponential `Sweep` evaluation; W3C WebAudio-matching `Biquad` (`Lowpass`, `Highpass`, `Bandpass` with `f64` DF-II Transposed state); `WaveShaper` drive (`tanh`) + bitcrush; sine AM; ADSR + `reverse` envelopes; per-material footstep retuning (`variant`); equal-power stereo panning; smoothed `Param` and bus transitions; `Stop` linear release fade.
  - Fixed 64-voice pool (steals oldest releasing voice, else oldest active voice).
  - Stereo 4-comb + 2-allpass damped feedback-delay cellar reverb (~0.45 s dark stone-cellar tail).
  - Stereo-linked soft-knee master limiter (-6 dB threshold, 6 dB knee, 12:1 ratio, 3 ms attack, 150 ms release + soft ceiling above 0.95 so output never exceeds `±1.0`).
- Native Bevy integration (`crates/client/src/audio.rs`):
  - `SynthStream` (`Asset`, `Decodable`) yields one `SynthDecoder` (`rodio::Source`, 48 kHz stereo) that drains the SPSC queue and renders 256-frame (~5.3 ms) stereo chunks into an inline fixed buffer with zero allocations, locks, or panics inside `Iterator::next`.
- Device-free WAV export: `cargo run -p audio --example render_wavs` renders all 35 shipped patches + `footstep_wood` and `footstep_water` (37 files, 48 kHz 16-bit stereo PCM) to `tests/out/nat2/` (git-ignored) without opening an audio device.

## Neon ear check

Neon (creative lead) inspected 24 rendered WAVs across all categories in `tests/out/nat2/` via audio file reading (zero host speaker playback) and issued **STRONG AUDIO SIGN-OFF (GO)**:
- Reverberant patches & stingers (`gunpowder`, `ko_bell`, `crystal`, `slime_flux`, `chord_swell`, `sting_victory`, `sting_defeat`): natural stone-cellar tail, zero metallic ringing, clean limiter headroom.
- Loops & ambience (`fire`, `acid`, `hover`, `retreat_pulse`, `rain`, `cellar_wind`, `drone_menu`, `match_pulse`, `sd_bed`): smooth sustained character and clean click-free release fades.
- Snappy SFX & footsteps (`cast`, `swift_cast`, `electric`, `flask`, `ui_click`, `footstep`, `footstep_wood`, `footstep_water`): crisp transients and distinct material retuning.

## Verification

1. Flake dev shells speaker safety:
   - `nix develop --command printenv ARTIFICERS_NO_AUDIO` → `1`
   - `nix develop .#headless --command printenv ARTIFICERS_NO_AUDIO` → `1`
2. Synth & director tests (`cargo nextest run -p audio`):
   - 35/35 passed (26 director + shipped tests, 9 device-free synth/queue/limiter/determinism tests).
3. Full local CI (`CI_JOBS=4 nice -n 10 scripts/ci.sh` with `ARTIFICERS_NO_AUDIO=1`):
   - `fmt`: pass
   - `scripts/check-deps.sh`: `check-deps: ok (10 crates)`
   - `scripts/check-wasm-bindgen.sh`: pass
   - `clippy -D warnings` (workspace incl. native client, `harness`/`net` `--all-features`, `net` on `wasm32`): pass
   - headless tests: 357 passed, 2 skipped; doctests: pass; `net --features wss`: 33 passed, 1 skipped; `harness --features online join_e2e`: 3 passed
   - native `client` tests: 65 passed (including `silent_mode_triggers_on_all_safety_switches`, `silent_mode_adds_no_audio_output_plugin`, `native_synth_decoder_streams_queued_commands_without_device`)
   - `trunk build`: pass (`116,902,516` B)
   - `scripts/p2p-proof.sh`: `p2p-proof: all green`
   - `INV-2` (native vs `wasm32-wasip1` via wasmtime): seeds 1, 7, 42 + 3 golden replays identical
   - Result: `=== ci: all green`
4. Browser UI walk A–F (`nice -n 10 nix develop --command node scripts/ui-walk.mjs`):
   - All 7 suites (A–F + F real) passed; UI-2 coverage 337/337 visible (100%), 236/236 actionable (100%), 0 layout findings, 0 console errors.
