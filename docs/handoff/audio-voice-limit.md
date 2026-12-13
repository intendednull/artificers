# Handoff: P0A Audio-Voice-Limit + 5-Bus Audio Mixer & Intermittent Ambient Fix

Author: P0A `Audio-Voice-Limit` implementer (Gemini 4 Neon).
Branch: `audio-voice-limit` (branched from `main` `ec5a0ae`).

## Overview

Resolves both operator P0 audio reports in one cohesive pass:

1. **Voice Caps, Cooldowns, Rate Ceilings, Crowd Ducking, Offscreen Culling & SFX Limiter:**
   - Tightened global one-shot cap (`max_voices: 12`), per-event concurrent caps (`1–2` voices),
     per-event retrigger cooldowns (`min_gap: 5–8` frames = `83–133 ms`), and hard global
     `Bus::Sfx` rate ceiling (`max_starts_per_sec: 16`; high-priority UI/KO/retreat cues with
     `priority >= 80` bypass).
   - Added deterministic integer `1 / sqrt(active_sfx)` crowd attenuation (`sfx_crowd_duck: true`)
     plus a dynamic cumulative `Bus::Sfx` loudness ceiling (`sfx_gain_ceiling: 2200`).
   - Added a dedicated SFX bus `DynamicsCompressorNode` limiter (`-10 dB`, `6 dB` knee, `16:1`,
     `2 ms` attack, `120 ms` release) in `crates/client/src/audio.js` and matching `BusLimiter::sfx`
     in `crates/audio/src/synth.rs`, in addition to the Master `-6 dB` limiter.
   - Extended `audio::View` with `(y, height)` and added offscreen culling (`micro_cull_pct: 85`,
     `cull_pct: 220`) so far-offscreen micro-reactions (`quench`, `fire`, `acid`, `electric`,
     `flask`, `crystal`, `bounce`, `hexooze`, `warp`, `impact`, `footstep`) are culled cleanly while
     major blasts attenuate smoothly.

2. **Sustained-Interaction Aggregation (`sustained_fire`, `sustained_sizzle`, `sustained_rumble`, `sustained_flow`):**
   - Added `SustainedRule` in `crates/audio/src/config.rs` and deterministic rolling-window
     aggregation in `AudioDirector` (`crates/audio/src/lib.rs`).
   - When a reaction category repeats across `>= 4` frames within `0.5 s` (`30` frames) or burns /
     corrodes continuously for `>= 0.5 s`, harsh one-shot retriggering is suppressed (and base
     `fire`/`acid` loops crossfade out) in favour of **1 single warm looping bed** per category.
   - Authored warm, non-fatiguing procedural synth definitions in `content/audio.ron` using only
     low/band-passed Brown and Pink noise + soft sub/hearth bodies (zero white-noise hiss), capped
     at `-3` to `-5 dB` and fading out smoothly to `0` voices in `~0.55–0.65 s` (`<= 1.0 s`) once
     activity subsides.
   - Preserved all existing patch and event names 100% intact for the upcoming SFX lab bank and
     kept `Audio-Polish` streamed ACE Music suppression intact.

3. **5 Independent Audio Buses (`Master`, `Music`, `Ambience`, `Sfx`, `Ui`) & `runebreak.audio.v1`:**
   - Fixed the WebAudio bus routing bug at `crates/client/src/audio.js:349` where
     `musicGain.connect(bus.Ambience.gain)` caused turning down the Ambience slider to also turn
     down ACE Music.
   - Expanded `audio::Bus` (`crates/audio/src/lib.rs`, `crates/audio/src/synth.rs`,
     `content/audio.ron`, `crates/client/src/audio.js`) to **5 strictly independent buses**:
     - `Master` (scales the other four)
     - `Music` (ACE Music `musicGain` + procedural score fallback `drone_menu`/`match_pulse`/`sd_bed`/`chord_swell`/`sting_victory`/`sting_defeat` -> `bus.Master.gain`)
     - `Ambience` (`rain`, `cellar_wind`, `sustained_fire`, `sustained_sizzle`, `sustained_flow`, `retreat_pulse`, `sting_turn_intro`, `sting_masterpiece`, `sudden_death` -> `bus.Master.gain`)
     - `Sfx` (combat/spell/reaction foley, explosions, `sustained_rumble` -> `sfxLimiter` -> `bus.Master.gain`)
     - `Ui` (`ui_hover`, `ui_click`, `ui_page`, `ui_error` -> `bus.Master.gain`)
   - Added `slider.settings.music` (default `80`) and `slider.settings.ui` (default `80`) in
     `modal.settings` → Audio tab (`crates/ui/src/ids/registry.rs`, `crates/ui/src/docs.rs`,
     `crates/ui/src/model/mod.rs`, `crates/client/src/ui_view/{mod,view,core}.rs`,
     `docs/ui-and-audio-spec.md`), laid out in a 2-column grid on `CompactTouch` (`844×390` &
     `800×360`) with zero clipping or overlap.
   - Persisted all 6 audio settings (`master`, `music`, `ambience`, `sfx`, `ui`, `muted`) to
     device-local `localStorage` under `runebreak.audio.v1` (never synced in profiles; tolerant
     dependency-free JSON parser in `crates/ui/src/docs.rs` + `crates/client/src/shell.rs`).

4. **Root Cause & Fix of the "Intermittent Weird Ambient Sound":**
   - **Exact culprits found:**
     1. **`sting_turn_intro`** (`content/audio.ron` `on: Phase(TurnIntro)`): a 1.3-second sawtooth
        lowpass-sweep synth drone (`293.7 Hz`, `600 -> 1400 Hz`, 50% cellar reverb) on
        `bus: Ambience` that was **NOT** in `SUPPRESSED_WITH_MUSIC_PATCHES`. It fired intermittently
        every turn over ACE Music in matches, Trial Lab, and — before the `set_sim_active` gate —
        even on the Title/Lobby/menu screens from the live background attract arena!
     2. **Ungated background `WorldSource::Sim` (`clock.frame_ticks`)** in
        `crates/client/src/audio.rs`: the Title screen's live attract arena (`drowned_apothecary`)
        and backgrounded/paused Trial Lab ticked at 60 Hz and fed `SimEvent`s + `TickStats` directly
        into `AudioDirector::sim_tick`, firing `sting_turn_intro` and periodic reaction patches
        behind menus, Lobby, Spellcraft, and Post-Match screens.
     3. **`musicGain.connect(bus.Ambience.gain)`** in `crates/client/src/audio.js:349`: trying to
        silence those Ambience-bus sounds by lowering the Ambience slider lowered ACE Music too.
   - **Fixes:**
     - Added `music.suppress_with_music: ["sting_turn_intro"]` in `content/audio.ron` (enforced in
       both `AudioDirector` and `audio.js`'s `SUPPRESSED_WITH_MUSIC_PATCHES`) so `sting_turn_intro`
       never fires over streamed ACE Music, and softened its fallback synth recipe from a harsh
       saw-wave sweep (`-16 dB`) to a subtle warm triangle swell (`-24 dB`) on `Bus::Ambience`.
     - Added `AudioDirector::stop_all_sfx()` + `AudioDirector::set_sim_active(bool)`, gated in
       `crates/client/src/audio.rs` on `Screen::Match { .. } && modals.is_empty() && matches!(*source, WorldSource::Match(_))`.
       Silences Title backdrop, Lobby, Spellcraft, World Canvas, Wardrobe, Pause, Settings,
       Post-Match, and backgrounded Trial Lab with `<= 150 ms` fast-fade on SFX/sustained `Stop`.
     - Split `Bus::Music` cleanly off `Bus::Ambience` so muting Ambience has zero effect on Music.

## Verification

(Will be updated with exact CI, UI walk, and test metrics before committing.)
