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

3. **5 Independent Audio Buses (`Master`, `Music`, `Ambience`, `Sfx`, `Ui`) & `artificers.audio.v1`:**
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
     device-local `localStorage` under `artificers.audio.v1` (never synced in profiles; tolerant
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

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from `flake.nix`).
All checks executed with `ARTIFICERS_NO_AUDIO=1` and `--mute-audio` on commit `56740fe` (this doc-only commit updates the Verification section below):

1. **Full CI (`scripts/ci.sh`):**
   - `cargo fmt --all --check`, `check-deps: ok (10 crates)`, `check-wasm-bindgen: ok`
   - `cargo clippy --workspace --all-targets -- -D warnings`, `clippy -p harness -p net --all-features`, `clippy -p net --target wasm32-unknown-unknown`
   - All 451 headless `nextest` tests + all doctests + `net --features wss` + `harness::join_e2e`
   - Native `client` `nextest` (including new `sim_audio_gating_silences_menus_title_backdrop_modals_and_post_match` and `AUDIO_STORAGE_KEY` checks)
   - `trunk build` (wasm32), `scripts/p2p-proof.sh` (two-tab WebRTC lockstep match), INV-2 native vs `wasm32-wasip1` (`wasmtime`) + golden replay corpus → **`=== ci: all green`**

2. **Permanent Audio Voice-Limit & Bus-Isolation CI Suite (`cargo nextest run -p audio --nocapture`):**
   - **45/45 passed, 0 failed, 0 skipped (1.86 s):**
     - `chain_739_explosion_storm_stays_under_voice_caps`: `max_oneshots=6` (`<= 12`), `max_sfx=8`, `peak_starts_per_sec=6` (`<= 16/s`), `gunpowder_plays=1` (739 blasts aggregated into `sustained_rumble`), `max_eff_gain=2199/2200`, fade-out `39 frames` (`0.65 s <= 1.0 s`).
     - `long_burn_and_sizzle_crossfade_to_sustained_bed_and_fade_out`: 1 voice each for `sustained_fire` (`peak_gain=631`) and `sustained_sizzle` (`peak_gain=562`), base `fire`/`acid` loops crossfaded out, `0` `quench` one-shots after 1 s, fade-out `33 frames` (`0.55 s <= 1.0 s`).
     - `match_end_and_screen_change_silence_all_sfx_within_one_second`: `0` active SFX voices & `0` live loops immediately on `MatchEnded` (`MusicState::Victory` preserved), `Cue::Menu`, `Cue::Crafting`, and `set_sim_active(false)`, and `0` commands emitted from background sim ticks while inactive.
     - `offscreen_micro_reactions_culled`: far-offscreen `quench`/`impact`/`footstep`/`fire` culled completely; offscreen explosions attenuated (`355` vs `1000` solo).
     - `sustained_flow_engages_on_liquid_churn_and_fades_out`: `sustained_flow` engages cleanly and fades out in `<= 1.0 s`.
     - `native_synth_sfx_limiter_bounds_stacked_explosions`: 8 simultaneous full-gain `gunpowder` + `sustained_rumble` voices bounded within `[-1.0, 1.0]` with zero NaN/clipping.
     - `five_buses_isolate_music_ambience_sfx_and_ui`: `ambience = 0` leaves `Bus::Music` level unchanged (and vice versa), verified in both `AudioDirector` and native `Synth` DSP rendering.

3. **Desktop Browser Walk (`node scripts/ui-walk.mjs`, `1280×720`):**
   - Suites A–F + Suite F (real lockstep match) + Keys-1 all **PASS**
   - `Music-1 / Audio-Polish soundtrack`: **PASS** (`manifest=ready, bootResume=true, bootDecoded=1, decoded=20, immediateStarts=1, suppressedBeds=0, credits=565x31, slots=title:menu -> lobby:menu -> crafting:crafting -> match:match -> post_match:defeat`)
   - **UI-2 coverage:** `393/393` registered IDs (`100%`), `288/288` actionable (`100%`)
   - **UI-8 layout findings:** `0` | **UI-10 console errors:** `0`

4. **Mobile Browser Walks (`node scripts/ui-walk.mjs --mobile tests/ui/mobile/suite_g_phone_play.json`):**
   - **`844×390` (`CompactTouch`):** Suite G (455 steps) + Audio-Polish (`suppressedBeds=0`, `credits=497x26`) + Mobile DOM & Multi-Touch Real Checks all **PASS** — **UI-2:** `272/272` (`100%`), `174/174` actionable (`100%`), **UI-8 layout findings:** `0`, **UI-10 console errors:** `0`.
   - **`800×360` (`CompactTouch`):** Suite G (455 steps) + Audio-Polish (`suppressedBeds=0`, `credits=497x26`) + Mobile DOM & Multi-Touch Real Checks all **PASS** — **UI-2:** `272/272` (`100%`), `174/174` actionable (`100%`), **UI-8 layout findings:** `0`, **UI-10 console errors:** `0`.

