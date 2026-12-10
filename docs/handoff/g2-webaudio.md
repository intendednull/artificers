# Handoff: G2 WebAudio backend + director wiring (branch `g2-webaudio`)

Author: G1/G2 implementer (Opus).

## Shape (tech §11.2)

```
SimClock.frame_ticks ─┐                                   ┌─ wasm: audio.js (WebAudio executor)
AudioCue messages ────┼─► client::audio::drive ─► AudioDirector ─► JSON batch ─┤
AudioSettings ────────┤   (after GameSet::Camera)                              └─ native: counted, silent
CameraRig → View ─────┘
```

- **All decisions live in the Rust director** (`crates/audio`): which patch plays, caps,
  stealing, gaps, ducking, pan, distance attenuation, the score. `audio.js` only executes
  `AudioCommand`s (Fable's condition on `inline_js`). The null backend therefore still tests
  everything that matters.
- **`crates/client/src/audio.rs`**: `AudioPlugin` (registered in `main.rs`). Per frame it feeds
  every applied sim tick, then the queued cues, then steps the director's 60 Hz clock by real
  time (≤ 8 steps per frame) with `View { x, width (cells), underground }`, and sends one JSON
  batch. `Cue::MatchStarted` is sent on the first frame of a real-sim scene, `Cue::Menu` for the
  synthetic scenes. The footstep table (`MatId → band-pass Hz, gain`) is computed here and handed
  to JS as data.
- **`crates/client/src/audio.js`** (wasm-bindgen local snippet, ~14 KB): builds each
  `content/audio.ron` patch: Osc / Noise (white, pink, brown buffers) / Partials / FM / Clicks
  sources, Biquad filters with sweeps, ADSR (and `reverse`), AM, crush/drive wave-shaper, per-voice
  StereoPanner, three buses (Master → limiter; Sfx, Ambience), a procedural 0.45 s cellar
  impulse on a ConvolverNode fed by per-bus sends (`reverb_pct`). `Play.semitones` transposes
  sources; `Play.variant` retunes the first filter from the footstep table.
- **Autoplay:** the `AudioContext` is created on the first `pointerdown`/`keydown`/`touchstart`.
  Before that, held loops are remembered and start with the context; one-shots are dropped.
- **`game.rs`** gained `SimClock.frame_ticks: Vec<(TickStats, Vec<SimEvent>)>` (every tick
  applied this frame), useful for cosmetics too (C3).

## Director additions (crates/audio, content/audio.ron `director:`)

- `EventKey::Footstep` / `Landed` with the material as `Play.variant`; `hover:` binds
  `TickStats.hover` (loop); `ambience.beds: ["rain", "cellar_wind"]`.
- `space:` Neon's ruling: 0 dB at view width ≤ 512 cells, linear (in amplitude) to −4 dB at
  ≥ 1024; on-screen 0 dB, linear to −6 dB at one view width off-centre, held (never muted).
  Positioned sounds only.
- `music:` per state: menu `drone_menu` (+ `chord_swell` every 480–720 frames, a deterministic
  walk), match `match_pulse`, sudden death `match_pulse` + `sd_bed` (+1 semitone / 2 rounds,
  restarted), victory/defeat stings. `AudioCommand::Music` is telemetry only.

## For D2 (UI view)

- Write `client::audio::AudioCue(Cue::Ui("ui_click"))` etc. Patch names: `ui_hover`,
  `ui_click`, `ui_page`, `ui_error`. `Cue::Menu` when entering title/lobby/editors,
  `Cue::MatchStarted { local_team, retreat_ticks }` when a match starts (the plugin's
  first-frame cue covers today's scene-only client).
- Write `client::audio::AudioSettings(Settings { master, sfx, ambience, muted })` from
  `modal.settings`. Mute zeroes the master bus and stops new one-shots.

## QA readout

`window.__brimstroke_audio`: `ctx` (state), `voices()` (live nodes), `live()` (patch names),
`counts` (plays per patch), `last` (64 most recent commands), `music`, `cost`
(`rust_us`/`js_us` EMA and max per frame), `snapshot()` (JSON). `?audiolog=1` prints
`AUDIO {snapshot}` every second.

## Verification (headless Chromium, SwiftShader, load 9–27 from other tracks)

```
node scripts/web-bench.mjs --query 'audiolog=1&cast_at=4&aim_deg=70' \
  --actions '1.5:keydown:Digit3;1.6:keyup:Digit3' --timeout 16
```

Brimstone Mortar (wand 3 of the default book), aim 70°: ctx running; cast; retreat pulse plus
8 ticks, stopped at Chaos; 13 gunpowder starts with ≤ 3 live (cap 4); 10 gas_flash with ≤ 2
(cap 2); 41 quench with ≤ 3 (cap 3); fire loop; ambience ducked to 0.501 then restored;
errors 0; no page exceptions. Walking/hovering (`KeyD`, `KeyW`): 11 footsteps, the hover loop
starting and stopping. Cost: director system 10–320 µs/frame EMA, JS ≈ 0.25–0.6 ms per
non-empty batch (peak ~7 ms on a frame building many voices), against 6–10 ms frame CPU.

## Open / TUNE(neon)

- All `TUNE(neon)` values in `audio.ron` (priorities, lens, gaps, `full`, stub patches
  `impact`, `retreat_pulse`), `UNDERGROUND_CELLS = 48`, the footstep table.
- Hover pitch-down with fuel needs fuel in `TickStats` (or a per-wizard hover readout).
- Cast layering by delivery module (UA §2.3): `SimEvent::Cast` has no delivery; the client can
  look it up from the seat's spellbook (A3) and send a variant.
- Peak JS cost on bursty frames: if it shows on real devices, pool noise sources or cap starts
  per batch in the director.
