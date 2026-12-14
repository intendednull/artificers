# Handoff: `Fix-RematchCD` (`QM-2`, `QM-3`, `QM-8`, `MF-P1-3`)

- **Branch:** `fix-rematch-cd`
- **Scope:** Surgical fixes for four Cycle 1 QA findings (`QM-2`, `QM-3`, `QM-8`, `MF-P1-3`) with zero `Cargo.*` changes, zero `PROTO_VERSION` changes (`PROTO_VERSION = 4`), and zero HUD/Lobby layout rewrites.

## Changes

### 1. `QM-2` (P1) — Local Spell Dock Cooldown & Swift State Isolation
- **`crates/client/src/play.rs` (`Net::facts`):**
  - Derived `dock_artificer` from `local_human_seat()` (falling back to `active` only for spectators where `local_seat.is_none()`), matching active artificer if owned by `local_seat`, else first alive artificer of `local_seat`, else any artificer of `local_seat` (so even KO'd local players never inherit an opponent's cooldowns).
  - Populated `HudFacts::spell_cooldowns` and `HudFacts::swift_cooldown` from `dock_artificer` rather than `active`.
  - Gated `HudFacts::swift_used` by `(local_seat.is_none() || t.active_seat == local_seat) && t.swift_used` so an opponent casting their Swift utility never stamps `USED` onto the local player's `[Q]` button.
  - Non-local turns still disable casting via `UiModel::can_act()`.
- **`crates/ui/src/shell.rs` (`ScriptedSim`):**
  - Added `sync_dock_cooldowns()` so stub/scripted matches also project `self.local`'s cooldowns onto `HudFacts` instead of overwriting them on opponent turns.
- **`crates/ui/src/lib.rs`:** Updated `HudFacts` doc comments to reflect local-HUD-seat semantics.

### 2. `QM-3` & `QM-8` (P2) — Relay Post-Match `New Room` & Continuing-Forfeit Guard
- **`proto::RoomCore` inspection:** `RoomCore` (`PROTO_VERSION = 4`) rejects all `LobbyOp`s and tokenless joins with `ErrorCode::InProgress` once a room leaves `Phase::Lobby`; in-place room reset is intentionally unsupported without a protocol change.
- **`crates/ui/src/model/hud.rs` (`view_hud_modal` & `hud_modal_click`):**
  - On a **completed Relay match** (`RoomKind::Relay`, `outcome.is_some()`): `btn.post.rematch` is labeled `"New Room"` and emits `[UiEffect::LeaveRoom, UiEffect::CreateRoom { name, mode, transport: RoomTransport::Relay }]`, cleanly closing the finished room and allocating a brand-new live Relay lobby where `Ready` toggles normally and friends can join without `err.join.in_progress`.
  - On a **continuing-match forfeit or no-contest** (`outcome.is_none()`, e.g., `"Forfeited — match continues without you"`): `btn.post.rematch` is **disabled** (`enabled: false`), and `btn.post.main_menu` is labeled `"Return to Title"`.
  - On **`RoomKind::P2pGuest`**: `btn.post.rematch` is disabled so guests never land in a dead lobby.
- **`crates/ui/src/model/lobby.rs`:** Made `LobbyForms::creating` and `RoomState::my_seat` `pub(super)` for the post-match `New Room` transition.
- **`crates/client/src/play.rs` (`ClientSim::tick`):** Guarded `rematch_lobby(l)` injection with `!n.is_remote()` so finished/forfeited remote rooms never push a fake unstarted lobby state into `UiModel`.

### 3. `MF-P1-3` (P1) — One-Click Local Quick Duel / vs-Bot `Rematch`
- **`crates/ui/src/model/hud.rs` (`hud_modal_click`):**
  - On a completed `RoomKind::Local` match, clicking `btn.post.rematch` resets HUD state, sets `Pending::Start`, and emits `[UiEffect::Lobby(LobbyOp::SetReady(true)), UiEffect::Lobby(LobbyOp::Start)]`, launching a fresh match in **1 click** with zero `Not Ready` lobby detour or red error banner.
- **`crates/client/src/play.rs`:**
  - Switched `Net::generation` assignment in `Net::begin_match()` to a process-wide monotonic `NEXT_GENERATION: AtomicU64` so single-frame `Match -> Match` rematches always trigger a full Bevy world/terrain/sprite rebuild in `game.rs`.
  - Mixed a monotonic `AtomicU64` counter into `entropy()` so back-to-back local rematches always receive a distinct match seed even within the same clock tick.
  - Cleared stale `HumanFrame` trigger flags (`end_turn`, `power`, `charge`) in `Net::begin_match()`.
- **UI walk suites updated for 1-click local Rematch:**
  - `tests/ui/suite_f_match_hud.json`
  - `tests/ui/mobile/suite_g_phone_play.json`
  - `tests/ui/real/suite_f_real_match.json`

## Automated Regression Tests Added (Rule 13)
- `crates/ui/src/model/hud.rs::tests::post_match_rematch_handles_local_relay_forfeit_and_p2p_guest` (`QM-3`, `QM-8`, `MF-P1-3`)
- `crates/client/src/play.rs::tests::hud_spell_cooldowns_reflect_local_seat_not_active_opponent` (`QM-2`)
- `crates/client/src/play.rs::tests::local_quick_duel_rematch_starts_fresh_match_in_one_click` (`MF-P1-3`)
- `crates/client/src/play.rs::tests::quick_duel_vs_easy_bot_on_each_map_reaches_a_result_and_rematches` (updated for 1-click rematch + fresh seed + generation bump)
- `crates/client/src/play.rs::tests::multiplayer_forfeit_leaves_promptly_while_duel_forfeit_finishes_normally` (asserts disabled `btn.post.rematch` and `"Return to Title"` on continuing-match forfeit, `QM-8`)
- `crates/client/src/relay_e2e.rs::relay_rematch_opens_fresh_joinable_room_not_zombie_lobby` (`QM-3`)

## Verification

All verification ran on an ephemeral Nix-enabled Fly Sprite against the merged branch commit `8bfe337` (cleanly merged with `main` `912d56f`, preserving `UX-0` tooltips, `P0B` real-time Trial Lab / cast-slot / sandbox Swift, and all `Fix-RematchCD` fixes; `rustc 1.97.1 (8bab26f4f 2026-07-14)`), followed by full teardown:

1. **Full CI gate (`./scripts/ci.sh`):** `=== ci: all green` (exit 0)
   - `cargo fmt --all --check`, `scripts/check-deps.sh` (10 crates), `scripts/check-wasm-bindgen.sh`, `cargo clippy --workspace --all-targets -- -D warnings` + `--all-features` + `wasm32-unknown-unknown`: PASS
   - Headless crates nextest: **512/512 passed** (2 skipped), including `ui::model::hud::tests::post_match_rematch_handles_local_relay_forfeit_and_p2p_guest`, `ui::model::hud::tests::trial_lab_defaults_no_cooldowns_on_and_tracks_active_spellbook`, `ui::model::tests::ux0_copy_scrub_and_baseline_tooltips_across_screens`, `ui::tests::tooltip_round_trips_and_builders_work`, and all headless UI suites A–G + crawlers
   - `net --features wss`: **40/40 passed** (1 skipped)
   - `harness --features online join_e2e`: **3/3 passed**
   - `client` native nextest: **97/97 passed**, including:
     - `play::tests::hud_spell_cooldowns_reflect_local_seat_not_active_opponent` (`QM-2`)
     - `play::tests::local_quick_duel_rematch_starts_fresh_match_in_one_click` (`MF-P1-3`)
     - `play::tests::quick_duel_vs_easy_bot_on_each_map_reaches_a_result_and_rematches`
     - `play::tests::multiplayer_forfeit_leaves_promptly_while_duel_forfeit_finishes_normally` (`QM-8`)
     - `relay_e2e::relay_rematch_opens_fresh_joinable_room_not_zombie_lobby` (`QM-3`)
     - `play::tests::trial_lab_realtime_7_slots_swift_respawn_reset_pause_and_exit` & `play::tests::trial_lab_cooldown_preview_auto_refreshes_and_respawns_on_death` (`P0B`)
     - `ui_view::tooltip::tests::desktop_tooltip_clamps_inside_viewport_on_all_edges` & `mobile_strip_avoids_pressed_half_and_respects_safe_area` (`UX-0`)
   - `trunk build`: PASS
   - `scripts/p2p-proof.sh`: `p2p-proof: all green` (20 turns, identical trail `c2fbe0a0cbfc70ed`, 0 console errors)
   - `INV-2` native vs `wasm32-wasip1`: seeds 1, 7, 42 + all 3 golden replays identical
2. **Desktop Browser Walk (`nix develop --command node scripts/ui-walk.mjs`, `1280×720`):** ALL GREEN
   - Suites A (134 steps), B (253), C (188), D (109), E (81), F (133), F (real, 55), Music-1 / Audio-Polish soundtrack, Keys-1 Real Rebind + Persistence + Live Match Cast, and `P0B Trial Lab 7-Slot + Keys-1 + Make Legendary + Bot Wand Isolation` (verified via targeted re-run exit 0 after a transient slot-4 timing hiccup on first run): **all pass**
   - `UI-2` coverage: **393/393 visible (100%)**, **288/288 activated (100%)**, 29 exempt
   - `UI-8` layout findings: **0**; `UI-10` console errors: **0**
3. **Mobile Browser Walk (`nix develop --command node scripts/ui-walk.mjs --mobile`, `844×390` `compact_touch`):** ALL GREEN (exit 0)
   - Suite G — Phone Landscape Play-First (462 steps, 211.6s), Music-1 / Audio-Polish soundtrack, Mobile DOM & Multi-Touch Real Checks (32.3s): **all pass**
   - `UI-2` coverage: **272/272 visible (100%)**, **174/174 activated (100%)**, 19 exempt
   - `UI-8` layout findings: **0**; `UI-10` console errors: **0**
