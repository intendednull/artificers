# Fix-CombatStats Handoff

**Branch:** `fix-combat-stats`
**Scope:** Surgical fixes for `QA-Combos-Terrain` findings `CT-4`, `Q5-11`, `Q5-7`, and `CT-2` (zero `Cargo.*` edits, zero `crates/sim/**` edits — `SIM_VERSION` untouched).

---

## 1. Root Causes & Fixes

### 1.1 `CT-4` (P1) — Environmental / Chain / Lava / Ring-Out KO Stats Recording `0` + Frozen HUD HP on KO
- **Stats attribution bug (`crates/client/src/play.rs`):**
  - `Net::record` previously gated all `m.stats` increments behind `if let Some(by) = by`. Because `crates/sim` emits `by: None` for every environmental/reaction source (gunpowder/oil chain-reaction `DamageCause::Blast`, `DamageCause::Tide`, `DamageCause::Contact`, `DamageCause::Status`, `DamageCause::Inferno`, `DamageCause::Fall`, `DamageCause::Slam`), `m.stats[...].env` could never become non-zero, `last_by` stayed `None`, and chain/lava KOs reported `dealt 0, env 0, self 0, KOs 0` + `"Cold Feet: nobody landed a blow"`. Likewise, `SimEvent::RingOut` with zero prior direct damage left `last_by == None` and credited neither `env` damage nor a KO.
  - **Fix:** Track `turn_seat`, `turn_cast`, and per-artificer `artificer_hp` on `Match` and extracted pure `apply_match_events`:
    - Explicit `by: Some(b)` continues to credit `dealt` / `env` / `self_dmg` and update `last_by`.
    - `by: None` damage now attributes cleanly:
      - `DamageCause::Status` credits `last_attacker` (else active opponent) to `env`, or victim's `self_dmg` if self-inflicted.
      - `DamageCause::Tide` credits the active opponent (or prior `last_attacker`) to `env` + `last_by`, or victim's `self_dmg` on an unassisted self-plunge.
      - Chain-reaction `Blast`, `Inferno`, `Contact`, `Fall`, and `Slam` credit the active opponent (`env` + `last_by`), or prior `last_attacker` before the victim casts this turn, or `self_dmg` when self-triggered.
    - `SimEvent::Knockout` credits `last_by` (falling back to the active opponent) with `+1` KO.
    - `SimEvent::RingOut` credits the active opponent (falling back to `last_by`) with the victim's remaining HP as `env` damage and `+1` KO (or victim `self_dmg` on a self ring-out).
- **Frozen HUD HP behind `modal.post_match` (`crates/ui/src/model/mod.rs`, `crates/client/src/ui_view/mod.rs`, `crates/client/src/play.rs`):**
  - On the match-ending tick, `UiAction::HudFacts` (0 HP) and `UiAction::MatchOver` (`Modal::PostMatch`) arrive in the same tick. `ui_view::sync` previously cached `synced.behind` only when `snap.open_modals.is_empty()`, so the backdrop behind `modal.post_match` rendered the stale pre-KO frame (e.g., `4 HP`) instead of `0 HP`.
  - **Fix:** Added `UiModel::view_screen(&self) -> UiSnapshot` to build the modal-free backdrop directly from live `UiModel` state on every sync, and clamped dead artificers (`!w.alive`) to `0 HP` in `Net::facts`.

### 1.2 `Q5-11` (P2) — Crimson `1s` Timer Behind `modal.post_match` on Unlimited Turn Timer
- **Root cause (`crates/ui/src/model/hud.rs`, `crates/client/src/ui_view/view.rs`, `crates/client/src/play.rs`):**
  - `sim::TurnPhase::TurnResolve` and `TurnIntro` report `ticks_left = Some(1..=60)` (`1s`) even when `phase_ticks.action == None` (`Unlimited`), and `view.rs` colored any `ticks_left <= 5s` crimson regardless of phase or `Modal::PostMatch`.
  - **Fix:**
    - `Net::facts` returns `ticks_left: None` once `self.finished()` is true; `UiModel::match_over` clears `hud.facts.ticks_left = None` and `aim = None`.
    - `UiModel::view_hud` renders `"∞"` across `Action`, `TurnIntro`, `TurnResolve`, and `MatchOver` when Turn Timer is `Unlimited`, and `"—"` on timed `MatchOver`.
    - `view::hud_timer_low(hud, match_over)` is `true` only during active timed `TurnPhase::Action` with `<= 5s` left; `hud_top_pill` hides the countdown on timed `MatchOver` and keeps `"∞"` in parchment on `Unlimited`.

### 1.3 `Q5-7` (P2) — Sudden Death Rising Lava Tide Banner
- **Fix (`crates/client/src/play.rs`, `crates/client/src/ui_view/mod.rs`, `crates/client/src/ui_view/view.rs`):**
  - `SimEvent::SuddenDeath` now triggers a 3 s high-priority HUD callout (`"SUDDEN DEATH — LAVA TIDE RISING!"` for `Calamity::LavaTide`, `"SUDDEN DEATH!"` otherwise) that wins over same-tick `"Your Turn!"` callouts and renders with a crimson border, crimson-tinted dark scrim, and fiery amber display text.
  - Added a persistent top-bar Sudden Death indicator (`· LAVA TIDE` on desktop / `· LAVA` on compact mobile, with amber round counter) driven by `play::sudden_death_active()` while `sim.turn().sudden_death` is true.

### 1.4 `CT-2` (P1) — Unimplemented Sudden Death Modes Marked Honestly
- **Fix (`crates/ui/src/model/lobby.rs`, `crates/client/src/ui_view/view.rs`):**
  - `select.lobby.sudden_death` keeps its canonical option keys (`Rising Lava Tide`, `Alchemical Storm`, `Ceiling Collapse`, `Runic Meltdown`, `Off`) so existing QA suites (`tests/ui/suite_b_lobby.json`, `tests/ui/mobile/suite_g_phone_play.json`) continue to pass without churn.
  - In the rendered view (`view::display_sudden_death` in both `value_text` and desktop/compact `dropdown`), unimplemented calamities display with a ` (Coming Soon)` suffix and subdued `ash` styling, and the lobby tooltip explicitly notes that `Rising Lava Tide` is active while other calamities are Coming Soon.

---

## 2. Permanent Automated Tests Added (Rule 13)

- `crates/client/src/play.rs`:
  - `play::tests::env_chain_blast_lava_tide_and_ringout_credit_stats_and_kos`
  - `play::tests::sudden_death_callout_is_not_clobbered_by_your_turn`
  - `play::tests::unlimited_quick_duel_ko_flushes_zero_hp_and_never_shows_crimson_1s`
- `crates/client/src/ui_view/view.rs`:
  - `ui_view::view::tests::unlimited_and_post_match_timer_never_crimson`
  - `ui_view::view::tests::sudden_death_display_marks_unimplemented_coming_soon`
- `crates/ui/src/model/hud.rs`:
  - `model::hud::tests::unlimited_and_match_over_timer_and_backdrop_hp_flush`
- `crates/ui/src/model/lobby.rs`:
  - `model::lobby::tests::sudden_death_tooltip_marks_coming_soon_honestly`

---

## 3. Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from `flake.nix`, run on Fly Sprite with `ARTIFICERS_NO_AUDIO=1`).

- `scripts/ci.sh` → **`ci: all green`**
  - `cargo fmt --all --check`, `scripts/check-deps.sh` (10 crates), `scripts/check-wasm-bindgen.sh`
  - `cargo clippy --workspace --all-targets -- -D warnings`, `harness` + `net --all-features`, `net --target wasm32-unknown-unknown`
  - Headless nextest: `513 passed, 2 skipped` (`sim..audio`) + `40 passed, 1 skipped` (`net --features wss`) + `3 passed` (`harness join_e2e`)
  - Native client nextest: `99 passed, 0 skipped`
  - `trunk build` (`dist/client-*_bg.wasm`), `scripts/p2p-proof.sh` (`p2p-proof: all green`), INV-2 native vs `wasm32-wasip1` + golden replay corpus (`ignis_v_volta_apothecary`, `vial_v_ignis_gallows`, `volta_v_vial_v_ignis_apothecary` identical)
- `node scripts/ui-walk.mjs` (1280×720) → **7/7 suites + Music-1 + Keys-1 + P0B Trial Lab PASSED**; UI-2 coverage `393/393 visible (100%)`, `288/288 activated (100%)`; `0` layout findings; `0` console errors.
- `node scripts/ui-walk.mjs --mobile tests/ui/mobile/suite_g_phone_play.json` (844×390) → **PASSED (455 steps)** + Music-1 + Mobile DOM & Multi-Touch Real Checks; UI-2 coverage `272/272 visible (100%)`, `174/174 activated (100%)`; `0` layout findings; `0` console errors.
