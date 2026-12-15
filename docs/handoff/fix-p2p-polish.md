# Fix-P2P-Polish Handoff

Branch: `fix-p2p-polish` (merged with `main` at `0f90eed`).

## Summary of Changes

### 1. P2P & Mobile Keyboard Polish (`ad2eb1d`, merged cleanly with `main` / QM-3 & Party-2)
- **Disable P2P zombie rematch:** `RoomKind::P2pHost` and `RoomKind::P2pGuest` now render `btn.post.rematch` disabled with an honest tooltip (`"Rematch isn't available for P2P yet — start a new P2P room"`) and ignore clicks on `btn.post.rematch` instead of dropping into a stale unstarted lobby. `RoomKind::Local` keeps instant Rematch and `RoomKind::Relay` preserves `main`'s QM-3 `"New Room"` flow.
- **Coalesce mobile `#artificers-kb-bar` input events:** `crates/client/src/shell.js` coalesces consecutive `type` events for the same input ID so 200+ char P2P invite/answer bursts never overflow `MAX_QUEUE` and truncate, and flushes the sanitised final value on `closeKbBar(true)`. Covered by `scripts/test-shell-kb.mjs` and the mobile real-DOM check in `scripts/ui-walk.mjs`.
- **Auto-close P2P host modal on guest connect:** When a guest joins a P2P host room, `modal.p2p_host` closes automatically and emits `toast.p2p.guest_connected` (styled with acid accent in `crates/client/src/ui_view/view.rs`), while `btn.lobby.copy_link` ("Invite Guest") remains available to invite additional guests.
- **Preserve P2P guest display name & omit guest Copy Link:** Custom display names entered in `modal.lobby_join` are forwarded through `P2pOp::GenerateAnswer` into the P2P guest lobby (falling back to `Artificer-XXXX` when blank), and P2P guests omit the permanently disabled `btn.lobby.copy_link` button.
- **Suites & E2E coverage:** Updated `tests/ui/suite_b_lobby.json`, `tests/ui/mobile/suite_g_phone_play.json`, and `scripts/p2p-e2e.mjs` to assert disabled P2P post-match rematch, guest-connected toast/auto-close, guest name preservation, and omitted guest Copy Link.

### 2. CI Flake Fix in `crates/client/src/play.rs`
- `play::tests::hud_spell_cooldowns_reflect_local_seat_not_active_opponent` previously seeded `RoomHost::new` with non-deterministic `entropy()` and pumped `RoomHost::pump(wall_ms())` against real wall-clock time while stepping `Net::step(16, ...)` with simulated 16 ms ticks, causing clock drift under load (~2/30 flake rate).
- Replaced `entropy()` with a deterministic counter-seeded closure (`seed_counter = 42`) and drove `RoomHost::pump(sim_now_ms)` with simulated monotonic `+16 ms` steps locked to `Net::step(16, ...)`.

## Verification Evidence

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

1. **Full CI gate (`scripts/ci.sh`):**
   - `=== ci: all green` (fmt, check-deps 10 crates, license-audit 643/643 crates & 0 local paths, wasm-bindgen pin `0.2.126`, clippy `-D warnings` workspace + wasm32 net, headless tests + doctests, `net --features wss`, native client tests, trunk WASM build, `p2p-proof: all green`, INV-2 native vs `wasm32-wasip1` identical across 3 seeds + 3 golden replays).
2. **Flake stress test (`cargo nextest run --locked -p client -E 'test(hud_spell_cooldowns_reflect_local_seat)' --stress-count 10`):**
   - `Summary [ 1.065s] 10/10 stress run iterations: 10 passed` (~0.106s/iter).
3. **Desktop UI walk (`node scripts/ui-walk.mjs`, `1280x720`):**
   - 10/10 suites (A, B, C, D, E, F, H, K, D real, F real) + Music-1 + Keys-1 + P0B Trial Lab passed.
   - `UI-2`: visible `475/475` (100%), activated `354/354` (100%), 43 exempt.
   - `UI-8` layout findings: `0`; `UI-10` console errors: `0`.
4. **Mobile UI walk (`node scripts/ui-walk.mjs --mobile --size 844x390`):**
   - Suite G (514 steps) + Music-1 + Mobile DOM & Multi-Touch Real Checks (incl. 220-char `#artificers-kb-bar` burst) passed.
   - `UI-2`: visible `299/299` (100%), activated `189/189` (100%), 33 exempt.
   - `UI-8` layout findings: `0`; `UI-10` console errors: `0`.
5. **Serverless WebRTC P2P E2E (`node scripts/ui-walk.mjs --p2p`):**
   - `p2p-e2e: PASS: match identical (20 turns, hash 2031757978973773), HostLeft toast in 222 ms, console errors 0`.
6. **Shell keyboard coalescing unit check (`node scripts/test-shell-kb.mjs`):**
   - `PASS test-shell-kb.mjs: 220-char burst coalescing + closeKbBar final-value flush`.
