# P0B Handoff: Real-Time Trial Lab, Spell Selection Sync, Opponent Wand Isolation & Mobile Pass Fix

- **Branch:** `p0b-trial-lab` (branched off `main` `c8182b2`, `SIM_VERSION 14`)
- **SIM_VERSION bump:** **0** (`crates/sim/**` untouched)
- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)`

## 1. Root Causes Fixed

1. **Trial Lab broken / wrong-spell casting & real-time sandbox (`crates/client/src/play.rs`, `crates/ui/src/model/{hud,forge}.rs`, `crates/ui/src/shell.rs`, `crates/client/src/ui_view/{core,mod}.rs`):**
   - Previously `ClientSim::start_sandbox()` forced `self.real = false` and delegated to `ScriptedSim`, leaving `play::match_running() == false` so `game.rs::follow_match()` rendered the Title Attract Scene (`MatchMode::Duel`) instead of a live sandbox, `forward_input()` early-returned, and `HeadlessShell` dropped `UiEffect::Sandbox` / `UiEffect::Painted`.
   - Implemented real-time `SandboxRuntime` inside `Net` (`Link::Sandbox`) directly driving `Sim` in `MatchMode::Sandbox` (`TurnPhase::Sandbox`, zero turns, zero turn timer, zero `SIM_VERSION` bump) with:
     - **Cooldowns OFF by default** (`HudState::begin(true)` sets `no_cooldowns = true`; `start_sandbox()` emits `UiEffect::Sandbox(SandboxOp::NoCooldowns(true))`).
     - **Preview cooldowns without softlock:** toggling `No Cooldowns` OFF shows real cooldown counters and automatically refreshes cooldowns after a short preview window (`SANDBOX_CD_TURN_MS`), while masking `TurnView::swift_used` in `TurnPhase::Sandbox` so `Swift` (`Q`) never locks on `USED`.
     - **Active Spellcraft book binding & live refresh:** `start_sandbox()` uses `self.active_book()` (not hardcoded `books[0]`), `hud_book()` uses `self.active_book()` outside lobby matches, and `forge_save_back()` calls `refresh_sandbox_book()` when returning to Trial Lab (including after `★ Make Legendary` swaps).
     - **Instant respawn & HP refill + `Reset Terrain`:** auto-respawns the Artificer cleanly after a brief 400 ms beat (`SANDBOX_RESPAWN_MS`) on self-KO/drown, spawns an initial target dummy, and wires `btn.sandbox.reset` ("Reset Terrain"), `btn.sandbox.spawn_dummy`, and world painting.
     - **Pause & exit isolation:** `Core::tick()` pauses local solo/Trial Lab sim stepping whenever any modal (`modal.pause`, Settings, etc.) is open or the active screen is not `screen.match_hud`; `ClientSim::stop()` immediately tears down `NET` on leaving Trial Lab.
   - Unified spell-slot source of truth across `input.wand`, `hud.selected_spell`, `Keys-1` bindings (`1..=7`, `E`/`R`, `Q` Swift, mouse bindings), HUD dock clicks, and `forward_input()` (`Act::Cast { slot, power }` calls `ui_view::select_spell(slot)` before `world_click`; `Act::Swift` routes via `ui_view::trigger_swift()`).

2. **Opponent wands following local mouse (`crates/client/src/{sprites,input,juice,camera}.rs`):**
   - Added `sprites::is_local_human_turn(&actors, live_human_turn)` and `resolve_artificer_aim()` so facing, `StaffPivot` rotation, `anim.cast_dir`, charge pose, spell tint, staff-tip point light (`juice.rs`), camera look-ahead (`camera.rs`), and aim-arc preview only read `LocalInput` when the active Artificer belongs to a locally controlled human seat.
   - Non-local active Artificers (bots and remote players) face `w.facing`, aim along synced `SimEvent::Cast.aim` during cast punch, and rest at `-35°`/`-145°` otherwise.

3. **Mobile `Pass` touch leak (`crates/client/src/ui_view/{view,input}.rs`, `crates/client/src/pointer.rs`):**
   - Added `Hit::Blocker` on disabled HUD widgets and `screen.match_hud` chrome regions (`actions`, `dock`, `pad`, `sandbox`, `pause`) so taps near or on `btn.hud.touch.pass` (and other HUD controls) never fall through to `canvas.hud.world` slingshot/aim.
   - Added 10 px touch-release slop on `Button`/`Toggle`/`Tab`, included `pointer.touch_active()` in `gate.pointer_captured`, and extended `touch_mouse_guard` to 40 frames.

## 2. Files Modified

- `crates/client/src/{play,input,sprites,juice,camera,pointer}.rs`
- `crates/client/src/ui_view/{core,input,mod,view}.rs`
- `crates/ui/src/model/{hud,forge}.rs`, `crates/ui/src/shell.rs`
- `scripts/ui-walk.mjs`, `tests/ui/suite_f_match_hud.json`
- `docs/handoff/p0b-trial-lab.md`

Untouched (zero collision with parallel tracks): `Cargo.toml`, `Cargo.lock`, `crates/sim/**`, `crates/content/**`, `crates/audio/**`, `content/audio.ron`, `crates/client/src/audio.*`, `crates/client/src/native_audio.rs`, `crates/proto/**`, `crates/net/**`, `crates/relay/**`, `crates/ui/src/{lib,keywords}.rs`, `crates/ui/src/ids/**`.

## 3. Permanent Automated Tests Added (Rule 13)

- **Rust unit tests:**
  - `sprites::tests::opponent_wand_does_not_track_local_mouse`
  - `play::tests::trial_lab_realtime_7_slots_swift_respawn_reset_pause_and_exit` (verifies `★ Make Legendary` swap + `Strip Apex` into Trial Lab, all 7 spell slots `0..=6` + repeated Swift `click` & `KeyQ`, pause freeze, `Reset Terrain`, and exit sim teardown)
  - `play::tests::trial_lab_cooldown_preview_auto_refreshes_and_respawns_on_death`
  - `ui::model::hud::tests::trial_lab_defaults_no_cooldowns_on_and_tracks_active_spellbook`
- **Browser CI walk checks (`scripts/ui-walk.mjs`, `--mute-audio`):**
  - **Desktop `1280×720` (`p0b_trial_lab_and_wand_isolation`):** enters Trial Lab, verifies `no_cooldowns` defaults ON, casts all 7 slots (`0..=6`) + repeated `KeyQ` Swift verifying exact `SimEvent::Cast` / `SimEvent::SwiftCast` records, verifies Pause freezes Trial Lab ticks, rebinds Spell 3 to `KeyF` via `Keys-1`, performs `★ Make Legendary` slot `0 <-> 6` + `Strip Apex` in Spellcraft, returns to Trial Lab and verifies HUD labels & cast slot IDs still match 100%, verifies `Reset Terrain` and Exit teardown (`running === false`), then runs Quick Duel and sweeps mouse left/right on Easy Bot's turn asserting `local_controlled === false` and resting wand angle (`-35°`/`-145°`).
  - **Mobile `844×390` (`mobile_real_dom_touch` #4 & #5):** verifies 2-tap `Pass` → `Pass?` in live Quick Duel with zero `hud.aim.angle` leak and clean turn end, plus Mobile Trial Lab real-time slingshot casts (slots 2 & 5) and Swift tap.

## 4. Verification Evidence

1. **Full CI gate (`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `ARTIFICERS_NO_AUDIO=1`):**
   ```bash
   CI_JOBS=2 NEXTEST_TEST_THREADS=2 ARTIFICERS_NO_AUDIO=1 nice -n 15 nix develop --command bash -c 'scripts/ci.sh'
   ```
   Result: **`=== ci: all green`** (fmt, dependency table, wasm-bindgen pin, workspace + `--all-features` + `wasm32 net` clippy `-D warnings`, headless nextest + doctests, `net --features wss`, `harness join_e2e`, native `client` nextest including all new P0B tests, `trunk build`, `p2p-proof: all green`, and `INV-2` native vs `wasm32-wasip1` identical hashes across seeds 1/7/42 and 3 golden replays).

2. **Full Desktop Browser Walk (`1280×720`, `--mute-audio`, ephemeral remote runner):**
   ```bash
   ARTIFICERS_NO_AUDIO=1 node scripts/ui-walk.mjs
   ```
   Result (exit 0):
   - `pass Suite A — Main Menu & Settings Round-Trip (129 steps, 82.6s)`
   - `pass Suite B — Lobby Creation, Relay / P2P Fallback Badges & Error Recovery (253 steps, 122.2s)`
   - `pass Suite C — Spellcraft Assembly, 5+2 Ultimates, Validation & Live Testbox (188 steps, 108.8s)`
   - `pass Suite D — World Canvas Painter & Map Validator (109 steps, 61.3s)`
   - `pass Suite E — Pixel Wardrobe & Anti-Camouflage Check (81 steps, 57.5s)`
   - `pass Suite F — Match HUD 5-Phase Walk, 5+2 Dock, Pause, Forfeit, Post-Match & Trial Lab (135 steps, 42.9s)`
   - `pass Suite F (real) — Quick Duel vs Easy Bot on the real lockstep sim (57 steps, 23.2s)`
   - `pass Music-1 / Audio-Polish soundtrack`
   - `pass Keys-1 Real Rebind + Persistence + Live Match Cast (14.2s)`
   - `pass P0B Trial Lab 7-Slot + Keys-1 + Make Legendary + Bot Wand Isolation (72.0s)`
   - `UI-8 layout findings at 1280x720: 0`, `UI-10 console errors: 0`

3. **Full Mobile Browser Walk (`844×390`, `--mute-audio`, ephemeral remote runner):**
   ```bash
   ARTIFICERS_NO_AUDIO=1 node scripts/ui-walk.mjs --mobile tests/ui/mobile/suite_g_phone_play.json
   ```
   Result (exit 0):
   - `pass Suite G — Phone Landscape Play-First (CompactTouch) (451 steps, 271.3s)`
   - `pass Music-1 / Audio-Polish soundtrack`
   - `pass Mobile DOM & Multi-Touch Real Checks (portrait gate, #artificers-kb-bar, floating joystick diag move+hover, Settings Joystick<->Buttons, slingshot cancel/cast, 2-finger pinch, Pass 2-tap no-aim-leak, mobile Trial Lab slingshot + Swift, 25.6s)`
   - `UI-2 coverage (browser, real input): visible 270/270 registered ids (100%), activated 172/172 actionable (100%), 19 exempt`
   - `UI-8 layout findings at 844x390: 0`, `UI-10 console errors: 0`
