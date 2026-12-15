# Handoff: Audio-Polish (Ambience Noise Fix, Immediate Music Start & ACE Music Attribution)

> Historical record. Preview hostnames use reserved example domains.

Author: Audio-Polish implementer (Gemini 4 Neon).
Branch: `audio-polish` (branched from `music1` `a5fcce7`).

## Overview

Addresses live `preview-two.example` audio feedback and ACE Music v1 Flash Community License §3
attribution requirements:

1. **Eliminated "rushing water" background noise & verified zero procedural music overlap.**
2. **Immediate menu music start (web + native):** early page-load prefetch in parallel with WASM,
   immediate startup `AudioContext.resume()`, pre-decoding before first gesture, zero-delay /
   zero-fade-from-zero start, and zero gesture gating on native.
3. **ACE Music attribution credits** in both `README.md` and the in-game Settings modal
   (`modal.settings`, Desktop & Mobile `CompactTouch`).

## Changes

### 1. Ambience Noise & Procedural Score Suppression
- **`crates/audio/src/lib.rs`:**
  - Added `AudioDirector::set_streamed_music(&mut self, active: bool)` / `streamed_music()`.
  - When `true`, `AudioCommand::Music` state transitions and all combat/UI SFX remain untouched,
    while synthesized ambience beds (`rain`, `cellar_wind`) and procedural score loops/swells/stings
    (`drone_menu`, `match_pulse`, `sd_bed`, `chord_swell`, `sting_victory`, `sting_defeat`) are
    stopped and suppressed. Toggling back to `false` restores the softened procedural fallback
    beds and active state loops cleanly.
- **`crates/client/src/audio.rs`:**
  - Syncs `director.set_streamed_music(backend::streamed_music_active())` at startup and each frame.
  - Fixes a frame-1 launch race where `WorldSource::Sim` (the live title-screen arena backdrop)
    emitted a transient `Cue::MatchStarted` before `ui_view::audio_out`'s `Cue::Menu` in the same
    frame, which previously aborted/evicted the preloaded `menu` track. Now queued frame-1 music
    cues are honored directly, and native/headless launches without UI emit their initial music
    state immediately on frame 1 with **zero gesture gating**.
- **`crates/client/src/audio.js`:**
  - Extended suppression to `SUPPRESSED_WITH_MUSIC_PATCHES` (`rain`, `cellar_wind`, `drone_menu`,
    `match_pulse`, `sd_bed`, `chord_swell`, `sting_victory`, `sting_defeat`) whenever streamed
    music is loading or ready (`!streamFallback && manifestState !== 'failed'`), eliminating both
    the constant rushing-water noise bed and any brief pre-manifest procedural bleed.
  - Coalesces `AudioCommand::Music` within a single batch before calling `syncMusic()`.
- **`content/audio.ron`:**
  - Softened fallback `rain` (low-energy brown bandpass at `-38 dB` + sparse gentle drops at
    `-34 dB`, removing highpass pink noise) and `cellar_wind` (`-36 dB`) so even offline fallback
    never produces harsh rushing-water noise. Combat and UI SFX patches were left untouched.

### 2. Immediate Menu Music Start
- **`web/index.html`:**
  - Inline boot prefetch fetches `music/manifest.json` and immediately begins downloading a
    weighted-keeper `menu` `.m4a` track in parallel with WASM download (`window.__artificers_music_preload`).
- **`crates/client/src/audio.js`:**
  - Creates `AudioContext` immediately in `audio_init()` and calls `ctx.resume()` right away at
    startup so browsers allowing autoplay (returning Chrome users with media engagement) play menu
    music immediately with zero click/tap.
  - Consumes `window.__artificers_music_preload` (or fetches directly as fallback) and runs
    `ctx.decodeAudioData()` immediately — even while `ctx.state === 'suspended'` — caching the
    decoded `AudioBuffer` in `preloaded` (at most 1 preloaded buffer, cleared as soon as playback
    starts or the slot changes).
  - Arms capture-phase unlock listeners (`pointerdown`, `touchstart`, `keydown`, plus `touchend` /
    `click` Safari fallback) **only** when `ctx.state !== 'running'`, calls `ctx.resume()`
    synchronously inside the gesture handler, disarms all unlock listeners once running, and starts
    the pre-decoded `menu` track immediately with **zero delay and zero fade-from-zero**
    (`gain.setValueAtTime(1, ctx.currentTime)`). Smooth crossfades (`0.8 s` / `1.2 s`) remain for
    subsequent slot transitions and track advances.
  - Exposes QA telemetry in `window.__artificers_audio.snapshot()`: `resumeAttempted`,
    `preloadedSlot`, `preloadedTrack`, `immediateStarts`, `suppressedActive`, `suppressedStarted`.

### 3. ACE Music Attribution Credits
- **`README.md`:**
  - Added a `## Credits & Audio` section crediting **[ACE Music](https://acemusic.ai)**
    (`ACE-Music-V1-Flash`) and pointing to `web/music/CREDITS.md`.
  - Updated `### Third-party assets` under `## License` to clarify that `MIT OR Apache-2.0` applies
    to the source code while bundled `.m4a` tracks in `web/music/` are under the ACE Music v1 Flash
    Community License output terms.
- **In-game Settings modal (`modal.settings`):**
  - Registered `readout.settings.credits` (`READOUT_SETTINGS_CREDITS`, `Role::Readout`) in
    `crates/ui/src/ids/registry.rs` and emitted it across all Settings tabs in
    `crates/ui/src/model/mod.rs` with value `"Soundtrack generated with ACE Music (acemusic.ai)"`.
  - Placed `readout.settings.credits` in the `modal.settings` footer row opposite `Close`
    (`crates/client/src/ui_view/layout.rs`, `crates/client/src/ui_view/view.rs`), adding zero extra
    vertical height on `CompactTouch` (`844×390`, `800×360`) and passing UI-2 (100% coverage) and
    UI-8 (0 layout findings).

### 4. Automated Tests
- **`crates/audio/tests/director.rs`:** `streamed_music_suppresses_ambience_beds_and_procedural_score`
  (verifies `0` plays / `0` live loops for all 8 suppressed patches across every `MusicState`,
  combat/UI SFX intact, and clean fallback toggle).
- **`crates/audio/tests/shipped.rs`:** `shipped_streamed_mode_has_zero_ambience_or_procedural_music_beds`
  and `shipped_fallback_ambience_beds_are_gentle`.
- **`tests/ui/suite_a_title_settings.json` & `tests/ui/mobile/suite_g_phone_play.json`:** assert
  `readout.settings.credits` contains `"ACE Music (acemusic.ai)"`.
- **`scripts/ui-walk.mjs`:** extended Music-1 check (now runs on both Desktop and Mobile) to verify
  pre-gesture `bootResumeAttempted`, pre-gesture `bootDecoded >= 1`, `immediateStarts >= 1`,
  `suppressedBeds = 0` across all screens, and `readout.settings.credits` rendered with non-zero
  bounds and `0` UI-8 layout findings.

## Notes for PM / `Nat-2` Merge into `main`

- `audio-polish` is branched from `music1` (`a5fcce7`, pre-`Nat-2`) and is deployable directly to
  `preview-two.example`.
- When merging `audio-polish` into `main` (which includes `Nat-2`'s native audio backend):
  1. In `crates/client/src/audio.rs` under `#[cfg(not(target_arch = "wasm32"))] mod backend`,
     wire `streamed_music_active()` to return `true` whenever `Nat-2`'s native streamed soundtrack
     is active (and `false` only when falling back to procedural audio), so `AudioDirector`
     automatically suppresses `rain`/`cellar_wind` and procedural score loops on native too.
  2. Verify `Nat-2`'s native backend starts menu playback immediately on the first
     `AudioCommand::Music { state: MusicState::Menu, .. }` (emitted on frame 1 at launch with zero
     gesture gate), while preserving `--no-audio` and speaker-safety mute flags.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

1. **Full CI (`scripts/ci.sh`):**
   ```sh
   CI_JOBS=4 CARGO_TARGET_DIR="$HOME/.cache/artificers-target/audio-polish" nice -n 15 nix develop --command bash -c 'scripts/ci.sh'
   ```
   - `cargo fmt --all --check`, `check-deps: ok (10 crates)`, `check-wasm-bindgen: ok`,
     `clippy -D warnings` (workspace incl. native `client` + `net` wasm32), headless `nextest`
     (incl. new `audio` and `ui` tests) + doctests, `net --features wss`, `harness` `join_e2e`,
     native `client` `nextest`, `trunk build`, `p2p-proof: all green` (0 console errors), and
     `INV-2` (seeds 1/7/42 + 3 golden replays identical).
   - Result: `=== ci: all green`.

2. **Desktop Browser UI Walk A–F + Real + Audio-Polish (`1280×720`, `--mute-audio`):**
   ```sh
   nice -n 15 nix develop --command node scripts/ui-walk.mjs
   ```
   - Suites A, B, C, D, E, F, and F (real) all `pass`.
   - `pass Music-1 / Audio-Polish soundtrack (manifest=ready, bootResume=true, bootDecoded=1, decoded=25, immediateStarts=1, suppressedBeds=0, credits=565x31, slots=title:menu -> lobby:menu -> crafting:crafting -> match:match -> post_match:defeat, lastTrack=b11__03_cooling_embers_defeat_2m_s1103)`
   - `UI-2 coverage (browser, real input): visible 338/338 registered ids (100%), activated 236/236 actionable (100%), 29 exempt`
   - `UI-8 layout findings at 1280x720: 0` · `UI-10 console errors: 0`.

3. **Mobile Browser UI Walk (`844×390`, `--mute-audio`):**
   ```sh
   nice -n 15 nix develop --command node scripts/ui-walk.mjs --mobile
   ```
   - `pass Suite G — Phone Landscape Play-First (CompactTouch) (410 steps, 167.3s)`
   - `pass Music-1 / Audio-Polish soundtrack (manifest=ready, bootResume=true, bootDecoded=1, decoded=13, immediateStarts=1, suppressedBeds=0, credits=497x26, slots=title:menu -> lobby:menu -> crafting:crafting, lastTrack=b09__02_sunken_kiln_craft_2m_s902)`
   - `pass Mobile DOM & Multi-Touch Real Checks (8.4s)`
   - `UI-2 coverage (browser, real input): visible 256/256 registered ids (100%), activated 160/160 actionable (100%), 19 exempt`
   - `UI-8 layout findings at 844x390: 0` · `UI-10 console errors: 0`.

4. **Mobile Browser UI Walk (`800×360`, `--mute-audio`):**
   ```sh
   nice -n 15 nix develop --command node scripts/ui-walk.mjs --mobile --size 800x360
   ```
   - `pass Suite G — Phone Landscape Play-First (CompactTouch) (410 steps, 191.8s)`
   - `pass Music-1 / Audio-Polish soundtrack (manifest=ready, bootResume=true, bootDecoded=1, decoded=14, immediateStarts=1, suppressedBeds=0, credits=497x26, slots=title:menu -> lobby:menu -> crafting:crafting, lastTrack=b09__02_sunken_kiln_craft_2m_s902)`
   - `pass Mobile DOM & Multi-Touch Real Checks (15.1s)`
   - `UI-2 coverage (browser, real input): visible 256/256 registered ids (100%), activated 160/160 actionable (100%), 19 exempt`
   - `UI-8 layout findings at 800x360: 0` · `UI-10 console errors: 0`.
