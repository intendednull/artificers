# Match replay and cast log

## SIM 19 integration

From the match summary, Watch Replay replays the recorded inputs in the arena. The first view keeps the opponent unobstructed. Use Log to see recent casts, Builds to inspect each player's recipes and Highlight to jump to two seconds before a knockout, reaction or Ultimate. Use the timeline for longer jumps. Replay speed cycles from normal through double, quadruple, quarter and half speed.

The Replays button on the title opens the last local recording, a file or a pasted code. This viewer retains the last played match in memory for the current session. An import does not replace that recording. Use Save .artreplay or Copy code to keep a match past reload. The browser handles file selection and downloads locally. Native development builds can use codes. The persistent library and hosted links are separate work.

### Playback and accounting

- One bounded indexing pass derives turn boundaries, the cast log, highlights and hash checks. Opening a viewer performs zero simulation ticks. The background budget is 48 ticks or about 5 ms per frame, whichever comes first. A single expensive tick may overrun it. A seek can span frames and discards its intermediate sound and visual effects.
- The room driver snapshots the scorecard and cast history with speculative local turns. Rollback and reconnection replace the affected totals as well as the world. The game hash and network protocol contain no reporting fields. Completed cast rows use shared storage until an actual append. Before copying the replay, a zero-tick advance publishes any turn hash settled during a concession. The regression checks that this does not advance the world or change its hash.
- Damage on a cast line requires a matching source seat. The explosion and knockout counts describe events during that part of the turn. Overlapping chains and environmental events have no individual cast IDs in SIM 19. Watch the scene to see which parts of a large burst came from the spell or from the terrain.
- A matching recording runs on the same simulation as live play. A different version gets a summary, highlights and builds. When the catalog itself differs, raw rune indices preserve what is known. The client never executes incompatible inputs. The archived SIM 18 fixture covers this route.
- The file validator excludes unlimited action timers. Preserve the exact timer for local playback and disable export for that match. Do not fabricate a finite action phase.

### Sharing and privacy

The room creation, join and party dialogs tell players that others can save their name, book and artwork in replays. An export includes display names, the map or a reference to a shipped arena, teams, recipes and character artwork, the input log and turn hashes. It omits seat tokens and connection metadata. Network skin payloads are validated and re-encoded without epitaphs before being put into the recording. An unusable cosmetic falls back to stock art. Replay files and codes use the same bounded decoder. Files are capped at 4 MiB before reading and checked again in Rust. The browser cancels stale picker results when the modal closes.

### Checks

- Run the UI, client, proto, net and agent tests. The viewer exercises old versions, earned gold in the first slot, local human attribution, bounded silent jumps, painted art and rejected speculative input.
- In a built client, run the standalone browser walk with `node scripts/ui-walk.mjs --replay` on desktop and with `--mobile --size 800x360` on touch. The walk downloads a recording, rejects a truncated file, imports the saved bytes, checks playback against the scorecard and opens the SIM 18 archive. Use the full walks for integrated navigation.

---

## Archived pre-integration implementation notes

The evidence below belongs to the earlier viewer branch. The integration details above supersede its UI, timing and compatibility descriptions.


**Branch:** `replay2-viewer`
**Specs:** `docs/handoff/replays-and-inspect-spec.md`, `docs/handoff/replay1-core.md`
**Owner:** Gemini 4 Neon

## 1. Summary

Replay-2 wires end-to-end deterministic match replay recording, shareable `arrp1.<base64url>` code export/import, an interactive non-modal Replay Playback Viewer (`screen.replay`), and the transparent Cast Log (`panel.post.cast_log` + `panel.replay.cast_log`) across both Desktop (`1280×720`) and Mobile Landscape (`844×390` `CompactTouch`) without modifying `crates/sim`, `crates/audio`, `Cargo.*`, or combat HUD layouts.

## 2. Implementation Architecture

### New Owned Modules
- **`crates/client/src/replay.rs`**
  - `ContentReplayValidator`: validates imported `ReplayFile` headers, shipped built-in vs custom map payloads, spellbooks (`sim::validate_spellbook`), and skins against `content::Tables`.
  - Pure-Rust URL-safe base64 `arrp1.<base64url>` codec backed by `net::replay::{encode_replay_file, validate_replay_file_with_tables}` (no new crate dependencies).
  - `CastLogRecorder`: records live casts (caster name/seat, round, spell slot/name, rune chain from `tables.modules`, damage/KO/chain-reaction summary, and highlight flags) bounded to 4,096 lines preserving highlights per spec §2.
  - `build_replay_file`: serialises completed local and online matches into `ARRP` containers, omitting built-in map blobs per spec §4 while retaining custom maps and skins.
  - `ActiveReplay`: drives a real deterministic `net::replay::ReplayPlayer<sim::Sim>` (with §10 `IncompatibleReplay` graceful banner fallback on version mismatch), supporting play/pause, `0.5×` / `1×` / `2×` / `4×` playback speeds, turn-step navigation (`< Turn` / `Turn >`), timeline scrubbing, restart, and full sim teardown + audio silencing on exit.
  - `REPLAY_STORE`: thread-local in-memory store holding the most recent completed match replay and active playback session.
- **`crates/ui/src/model/replay.rs`**
  - `ReplayState`, bounded 4,096-line `push_bounded_cast_log`, time/scrubber helpers, `Screen::Replay` view builder, Post-Match Cast Log & Watch/Export Replay integration, and keyboard shortcuts (`Space`, `KeyF`, `ArrowLeft`, `ArrowRight`, `KeyL`, `Escape`).
  - Filter cycling (`All | Highlights | Me`) over the Cast Log.
- **`crates/client/src/ui_view/replay.rs`**
  - Desktop (`REPLAY_DESKTOP`) and Mobile (`REPLAY_COMPACT`) layout regions, touch-sized compact labels, and color-coded scrollable `spawn_cast_log_panel` renderer.

### Minimal Integration Hooks
- `crates/ui/src/lib.rs`: `CastLogEntry`, `CastLogFilter`, `ReplaySpeed`, `ReplayFacts`, `ReplayOp`, `UiAction::{ReplayFacts, ReplayExported, ReplayImportFailed}`, `UiEffect::Replay`, and `#[serde(default)]` `cast_log` / `has_replay` on `PostMatchFacts`.
- `crates/ui/src/ids/{mod,registry}.rs`: removed `"panel.post.cast_log"` from `PLANNED`; registered 18 `Scope::Both` QA IDs (`screen.replay`, `btn.title.replay_import`, `panel.post.cast_log`, `btn.post.watch_replay`, `btn.post.export_replay`, `err.import.invalid_replay`, `readout.replay.status`, `btn.replay.play_pause`, `btn.replay.speed`, `btn.replay.prev_turn`, `btn.replay.next_turn`, `slider.replay.timeline`, `btn.replay.restart`, `btn.replay.toggle_log`, `btn.replay.log_filter`, `panel.replay.cast_log`, `btn.replay.export`, `btn.replay.exit`).
- `crates/ui/src/model/mod.rs`: hooks for `Screen::Replay`, `DocKind::Replay`, Post-Match replay delegation, Title `Import Replay` button (`topright`), and leak/reset handling (zero edits to `hud.rs`).
- `crates/ui/src/shell.rs`: `SimService::replay` + `ScriptedSim` synthetic Cast Log and `arrp1.stub` replay support.
- `crates/client/src/{main,game,play,audio}.rs` and `crates/client/src/ui_view/{mod,core,layout,view}.rs`: wires `ActiveReplay` into the renderer (`follow_match`), records completed matches on match finish, gates `Screen::Replay` sim audio on `replay::is_audio_playing()` so pause/seek/exit silences audio, and registers `screen.replay` layout regions.
- `tests/ui/{suite_f_match_hud.json,real/suite_f_real_match.json,mobile/suite_g_phone_play.json}`: permanent automated walk coverage of Post-Match Cast Log, Watch/Export Replay, all Replay Viewer transport controls, Import Replay invalid rejection + valid playback, and Exit Replay.

## 3. Verification Evidence

**Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` (Nix flake default shell on Fly Sprite)

### Full CI (`scripts/ci.sh`, `ARTIFICERS_NO_AUDIO=1`)
- `cargo fmt --all --check`: **PASS**
- `scripts/check-deps.sh`: **PASS** (`check-deps: ok (10 crates)`)
- `scripts/check-wasm-bindgen.sh`: **PASS** (`check-wasm-bindgen: ok`)
- `cargo clippy --workspace --all-targets -- -D warnings` (native client included): **PASS**
- `cargo clippy -p harness -p net --all-features --all-targets -- -D warnings`: **PASS**
- `cargo clippy -p net --target wasm32-unknown-unknown --all-targets -- -D warnings`: **PASS**
- Headless tests (`cargo nextest run` + doctests): **514 passed, 2 skipped**
  - Includes 4 new `ui::model::replay` unit tests (transport controls, speed cycling, bounded 4,096-line highlight-preserving Cast Log, Cast Log filtering & formatting).
- `net --features wss`: **40 passed, 1 skipped**
- `harness --features online -E 'binary(join_e2e)'`: **3 passed, 0 skipped**
- Native client tests (`cargo nextest run -p client`): **94 passed, 0 skipped**
  - Includes 3 new `client::replay` permanent regression tests:
    - `recorded_match_rbrp_round_trip_and_deterministic_playback_hash_parity` (deterministic recorded match -> `ARRP` `arrp1.` encode/decode -> `ReplayPlayer<Sim>` playback matching final `state_hash()` bit-for-bit)
    - `replay_code_rejects_corrupt_and_invalid_inputs`
    - `active_replay_lifecycle_pause_speed_scrub_and_exit`
  - Includes `ui_view::layout::every_reachable_node_is_placed` verifying `screen.replay` placement.
- Wasm client (`trunk build`): **PASS**
- P2P fallback (`scripts/p2p-proof.sh`): **PASS** (`p2p-proof: all green`, 0 console errors)
- INV-2 cross-target determinism (native vs `wasm32-wasip1` under `wasmtime`): **PASS** (seeds 1, 7, 42 + 3 golden replay fixtures identical)

### Browser UI Walks (Headless Chromium on Fly Sprite)
1. **Desktop (`node scripts/ui-walk.mjs --shots ...`, `1280×720`) — PASS (`exit 0`):**
   - Suites A–F + Suite F (real lockstep match) + Music-1 + Keys-1 all passed.
   - `UI-2 coverage (browser, real input)`: **411/411 visible (100%), 301/301 activated (100%)**, 0 unseen, 0 unactivated.
   - **`UI-8 layout findings at 1280x720: 0`**
   - **`UI-10 console errors: 0`**
2. **Mobile (`node scripts/ui-walk.mjs --mobile --shots ...`, `844×390` `CompactTouch`) — PASS (`exit 0`):**
   - Suite G (490 steps) + Music-1 + Mobile DOM & Multi-Touch checks all passed.
   - `UI-2 coverage (browser, real input)`: **290/290 visible (100%), 187/187 activated (100%)**, 0 unseen, 0 unactivated.
   - **`UI-8 layout findings at 844x390: 0`**
   - **`UI-10 console errors: 0`**

### Visual Inspection (Desktop `1280×720` & Mobile `844×390`)
Pulled and visually inspected screenshots of `screen.replay.png`, `modal.post_match.png`, `modal.import_code--err.import.invalid_replay.png`, and `screen.title.png` on both viewports:
- `screen.replay` renders clean top status + `Cast Log` / `Export` / `Exit Replay` controls, translucent right Cast Log drawer with filter cycle, and centered bottom Timeline scrubber + transport buttons (`Restart` / `< Turn` / `Pause` / `Turn >` / `Speed`) with zero overlap or clipping.
- `modal.post_match` renders populated Cast Log entries cleanly above `Watch Replay | Export Replay | Rematch | Main Menu` (compact `Replay | Export | Rematch | Menu` on mobile).
- `screen.title` places `Import Replay` (`Replay` on mobile) cleanly in the top-right bar next to `Settings`, keeping the left action rail untouched.
- `modal.import_code` displays the invalid replay error banner cleanly on both viewports.

## 4. Scope & Rule Compliance
- Zero `Cargo.toml` / `Cargo.lock` / `flake.*` edits.
- Zero `crates/sim` edits (`SIM_VERSION` untouched).
- Zero `crates/audio`, `hud.rs`, `forge.rs`, `canvas.rs`, `wardrobe.rs`, or `lobby.rs` edits.
- Zero screenshots committed; Rule 10 clean (no local paths or secrets).
