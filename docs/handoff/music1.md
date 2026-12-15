# Handoff: Music-1 Streamed Soundtrack (branch `music1`)

Author: Music-1 implementer (Gemini 4 Neon).

## Overview

Adds the streamed ACE-Music-V1-Flash soundtrack to the web client with zero bytes added to the
WASM binary, dual-deck WebAudio crossfading, mobile first-gesture unlock, weighted-keeper shuffle
bags, and automatic fallback to the procedural score when offline or on decode/fetch error.

## Assets (`web/music/`)

- **Tracks:** 19 `.m4a` clips (all 19 referenced in the source picks manifest; 0 missing),
  totalling **40,210,245 bytes (38.35 MiB / 40.21 MB)** — under the 45 MB cap, no transcode needed:
  - `menu` (4 tracks, 2 keepers; `trim_end_s: 116.0` on `b04__01_overgrown_rune_pulse_2m_s311`)
  - `match` (3 tracks)
  - `sudden_death` (2 tracks, 2 keepers)
  - `victory` (2 tracks)
  - `defeat` (4 tracks, 2 keepers)
  - `crafting` (2 tracks, 1 keeper)
  - `exploration` (2 tracks, 1 keeper — manifest only, reserved)
- **`web/music/manifest.json`:** clean repo-relative manifest (stripped `root`, local paths, and
  operator notes; `audio` entries are filenames relative to `music/`).
- **`web/music/CREDITS.md`:** model (`ACE-Music-V1-Flash`), per-track provenance (`clip_id`,
  `slot`, `duration_s`, `lufs`, `seed`, `saved`, `prompt`), and explicit ACE Music v1 Flash
  Community License output terms (Sections 1.5, 5.3, 6.2 & Exhibit A).
- **`web/index.html`:** `<link data-trunk rel="copy-dir" href="music" />` copies `web/music/`
  into `dist/music/` outside the WASM module.

## Relay (`crates/relay/src/statics.rs`)

- Added `"m4a" => "audio/mp4"` to `content_type()`.
- Added `cache_control()` returning `"public, max-age=86400"` for `music/*.m4a` and
  `"public, max-age=300"` for `music/manifest.json` (while preserving `"no-cache"` for
  `index.html` and immutable caching for hashed trunk assets).
- Added async unit test `statics::tests::music_assets_get_audio_mp4_and_cache_headers`.

## Audio Director & UI Slots (`crates/audio`, `content/audio.ron`, `crates/client/src/ui_view/mod.rs`)

- Added `MusicState::Crafting` and `Cue::Crafting` (`crates/audio/src/lib.rs`,
  `crates/audio/src/config.rs`); kept edits strictly to the slot enums and director music config
  (native audio backend untouched for Nat-2).
- Added fallback `crafting: ["drone_menu"]` in `content/audio.ron`.
- Updated `ui_view::audio_out` (`crates/client/src/ui_view/mod.rs`) to emit:
  - `Cue::Crafting` on `screen.spellforge`, `screen.world_canvas`, and `screen.pixel_wardrobe`.
  - `Cue::Menu` on Title / Lobby / Settings (idempotent across Title ↔ Lobby ↔ Settings).
  - Match (`Cue::MatchStarted`), Sudden Death (`SimEvent::SuddenDeath`), and Victory/Defeat
    (`SimEvent::MatchEnded` → `modal.post_match`, crossfading out on Rematch / Main Menu) continue
    to flow through the director.

## WebAudio Streamer (`crates/client/src/audio.js`)

- **Decode pipeline:** `fetch()` → `arrayBuffer()` → `ctx.decodeAudioData()` →
  `AudioBufferSourceNode` (no `<audio>` / MediaElement).
- **Memory bound:** at most 1 `activeDeck` buffer + 1 `outgoingDeck` buffer during a crossfade;
  `destroyDeck()` stops, disconnects, clears `source.buffer`, and drops references once the fade
  completes (and immediately evicts any previous outgoing deck on rapid slot changes).
- **Mobile first-gesture unlock:** remembers `desiredSlot` across `AudioCommand::Music` commands
  received before unlock and starts streaming as soon as a `pointerdown` / `touchend` / `click` /
  `keydown` (or `visibilitychange`) transitions `AudioContext` to `running`. Unmuted by default.
- **Weighted-keeper shuffle bag:** shuffles `saved: true` keepers first, then remaining tracks,
  and swaps out any reshuffle-boundary repeat when a slot has >1 track.
- **Crossfades & trim advance:** 1.2 s for `menu` / `crafting` / `match` / track advance; 0.8 s
  for `sudden_death` / `victory` / `defeat`. Schedules next-track advance at
  `(track.trim_end_s ?? audioBuffer.duration) - 1.2` s (`trim_end_s: 116.0` on `b04__01`).
- **Idempotency:** repeated `AudioCommand::Music` for the active slot (including Title ↔ Lobby ↔
  Settings and `SuddenDeath` transpose climbs) never restarts playback.
- **Routing:** `source → deckGain → musicGain (0.50) → bus.Ambience.gain → bus.Master.gain →
  limiter`, so Ambience/Master sliders, Mute (`M`), and explosion ducking all apply automatically.
- **Procedural score suppression & fallback:** once `music/manifest.json` loads, suppresses the
  6 procedural score patches (`drone_menu`, `match_pulse`, `sd_bed`, `chord_swell`,
  `sting_victory`, `sting_defeat`) while keeping every procedural SFX (`rain`, `cellar_wind`,
  stings, foley, UI). If manifest load, fetch, or decode fails (offline), restores the procedural
  score silently without console errors.
- **Stale-fetch cancellation & QA telemetry:** cancels superseded fetches with `AbortController`
  + sequence guard; exposes `musicSlot`, `musicTrack`, `musicManifest`, `musicDecoded`, and
  `musicFallback` in `window.__artificers_audio.snapshot()`.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

1. **Full CI + release WASM size gate:**
   ```bash
   CI_WEB_RELEASE=1 CI_JOBS=4 CARGO_TARGET_DIR=$HOME/.cache/artificers-target/client nice -n 10 scripts/ci.sh
   ```
   - `check-deps: ok (10 crates)`, `check-wasm-bindgen: ok`, `clippy -D warnings` (workspace + wasm32), headless & native client `nextest`, `p2p-proof: all green`, `INV-2` (seeds 1/7/42 + 3 golden replays identical).
   - `wasm-size: client-1f7be3e8e0346050_bg.wasm raw=27391131 B (26.12 MiB), brotli=4848628 B (4.62 MiB), budget=5000000 B (4.77 MiB)` → `wasm-size: ok (151372 bytes headroom)`.
   - `=== ci: all green`.
2. **Relay MIME & cache test:**
   ```bash
   CARGO_TARGET_DIR=$HOME/.cache/artificers-target/client nice -n 10 nix develop .#headless --command cargo nextest run -j 4 -p relay --no-capture statics::tests::music_assets_get_audio_mp4_and_cache_headers
   ```
   - `PASS [ 0.010s] (1/1) relay statics::tests::music_assets_get_audio_mp4_and_cache_headers`.
3. **Browser UI Walk A–F + Music-1 snapshot check (`--mute-audio`):**
   ```bash
   nice -n 10 nix develop --command node scripts/ui-walk.mjs
   ```
   - Suites A, B, C, D, E, F, and F (real) all `pass`.
   - `pass Music-1 streamed soundtrack (manifest=ready, decoded=22, slots=title:menu -> lobby:menu -> crafting:crafting -> match:match -> post_match:defeat, lastTrack=b13__01_ash_moss_reset_defeat_100s_s1301)`.
   - `UI-2 coverage: visible 337/337 (100%), activated 236/236 (100%)`; `UI-8 layout findings: 0`; `UI-10 console errors: 0`.
4. **Container deploy smoke:**
   ```bash
   DOCKER_HOST="unix://$XDG_RUNTIME_DIR/docker.sock" CI_JOBS=4 CARGO_TARGET_DIR=$HOME/.cache/artificers-target/deploy nice -n 10 scripts/stage-deploy.sh --smoke
   ```
   - `wasm-size: ok (151787 bytes headroom)` (`4848213 B` brotli).
   - `smoke: GET /music/manifest.json status: 200`, `content-type: application/json`, `cache-control: public, max-age=300`.
   - `smoke: GET /music/b04__01_overgrown_rune_pulse_2m_s311.m4a status: 200`, `content-type: audio/mp4`, `cache-control: public, max-age=86400`.
   - `PASS [ 0.751s] (1/1) relay::e2e external_relay_two_players_converge`.
   - `idle footprint: 784KiB / 256MiB mem, 0.04–0.07% cpu, 3 pids`; `image 136MB (compressed 52M), relay 2.3M, dist 70M`; `smoke: ok`.

## Notes for PM / Release

- **Missing-track check:** all 19 `audio` entries in the source picks manifest exist under `<root>/clips/` and were copied (0 missing). Total `.m4a` asset size is **40,210,245 B (38.35 MiB / 40.21 MB)**; `web/music/` total incl. `manifest.json` (6,529 B) and `CREDITS.md` (17,891 B) is **40,234,665 B (38.37 MiB / 40.23 MB)**.
- **License / attribution note:** `ACE-Music-V1-Flash` uses the **ACE Music v1 Flash Community License Agreement** (Copyright © 2026 TimeDomain, Inc.). We ship only pre-rendered audio `Outputs` (no weights); Section 6.2 claims no licensor rights in Outputs, while Section 5.3 prohibits using Outputs to train/distill other AI models and Exhibit A (AUP) applies. Documented explicitly in `web/music/CREDITS.md` (with the `[ACE Music](https://acemusic.ai)` link); PM/operator may also wish to decide whether to add an `ACE Music` credit link to `README.md` or an in-game credits panel.
- **Native audio untouched:** `crates/client/src/audio.rs` was not modified; `crates/audio` changes are limited to `MusicState::Crafting`, `Cue::Crafting`, and `Music::crafting`.

