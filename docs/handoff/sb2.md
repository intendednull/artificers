# SB-2 handoff: Observation v3, 7-slot CLI/Actions, and Tactical Bot Budget

Branch `sb2-agent-bot` (from `sb0-contract`). Implements **SB-2** per `docs/handoff/artificer-spec.md` (§0, §5, §6, §10, §12) across `crates/agent/` and `crates/harness/`.

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

## What changed

### 1. Observation v3 & `brief` Budget Cascade (`crates/agent/src/obs.rs`)
- Removed SB-0's temporary `#[serde(rename = "wizards")]` and `#[serde(rename = "wands")]` shims on `Observation`: wire JSON now emits `v: 3`, `artificers`, and `spells` (seven flat 1-based slots `1..=7`).
- Added `SpellObs::ult: bool` (`true` for Ultimate slots `6..=7` / internal `5..=6`, omitted when `false` on standard slots `1..=5`).
- Implemented the `Detail::Brief` not-ready elision rule (`artificer-spec.md` §6): at `Detail::Brief`, spells that are not ready (`!ready`, e.g. `cd > 0`) serialise strictly as `{slot, delivery, cd}` while retaining full Rust struct fields for `artificers-cli match observe` options formatting; ready spells send full rows (including `modules` and `"ult": true` on Ultimates).
- Implemented Fable's `Detail::Brief` 800-token compaction cascade (`compact_brief`, levels 0–5, applied only while `approx_tokens() > 800`):
  - Level 0: unchanged (duels always remain byte-identical to level 0).
  - Level 1: `you` and the 2 nearest living others keep full rows; other Artificers serialise as `{id, team, pos, hp}`.
  - Level 2: keep last 6 events.
  - Level 3: keep 3 hazards nearest to `you`.
  - Level 4: only `you` and the 1 nearest living other keep full rows.
  - Level 5: keep last 3 events.

### 2. Action Schema, Events, Aim & Harness CLI (`crates/agent/`, `crates/harness/`)
- `crates/agent/src/action.rs`: switched `StepJson::Cast` from `"wand"` to `"slot"` (`1..=7` 1-based JSON -> `0..=6` internal `Step::Cast`), rejected legacy `"wand"` via `deny_unknown_fields`, and updated validation/rejection text to Artificer / spell / slot terminology.
- `crates/agent/src/aim.rs`: raised `ShotParams::of_spell` `Copies` clamp from `3` to `5` (`artificer-spec.md` §2) with saturating modifier scaling.
- `crates/agent/src/events.rs`: updated cast event lines to `T{t} W{n} cast spell {slot}` (tagging Ultimate slots 6–7 with `(Ultimate)`) and updated Gust utility description (`artificers`).
- `crates/harness/src/matchcmd.rs`: switched `artificers-cli match preview` flag from `--wand` to `--slot` (`1..=7`), updated `USAGE`, `YOUR OPTIONS` (tagging Ultimates `[ULT]` while preserving Q4-4 unambiguous cooldown wording), worked examples (`{"slot": ...}`, `cast {slot: 1-7, ...}`), and preview output (`preview slot N [ULT]`, `artificer W...`).
- `crates/harness/src/join.rs`: updated test URL fixtures for the second preview deployment.

### 3. Tactical Bot 7-Slot Budget & Ultimate Shortlisting (`crates/agent/src/bot.rs`)
- Preserved the `1 104` previews-per-position budget (`TACTICAL_PREVIEW_BUDGET = 1_104`, 6 powers): `<= 4` ready slots keep the exact 46-angle baseline grid; `> 4` ready slots thin symmetrically (`5 -> 36`, `6 -> 30`, `7 -> 26` angles, `7 * 26 * 6 = 1 092 <= 1 104`).
- Updated `shortlist_candidates` (`SHORTLIST_MAX = 6`): every ready Ultimate's best valid shot (`slot >= 5`) is always kept, then the highest-scoring ready standard slots' best shots, then the next best distinct shots overall, ranked deterministically for `verify()` replays.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

1. **Formatting & Clippy:**
   - `cargo fmt --all -- --check`: pass (exit 0).
   - `cargo clippy -j 2 -p agent -p harness --all-targets -- -D warnings`: pass (0 warnings, exit 0).
   - `cargo clippy -j 2 -p harness --all-features --all-targets -- -D warnings`: pass (0 warnings, exit 0).
2. **Unit, Integration & Doc Tests:**
   - `cargo nextest run -j 2 -p agent -p harness`: **all passed** (exit 0; 30 `agent` tests + 28 `harness` tests, 0 failed, 1 ignored `c4_soak`).
   - `cargo test -j 1 --doc -p agent -p harness`: pass (exit 0).
3. **Brief Token Budget (`agent::agent::brief_observation_budget_on_5_plus_2_and_worst_case`):**
   - 5+2 duel `drowned_apothecary` (level 0, 7 ready, 12 events, 5 hazards): **717 tokens** (≤ 800).
   - 5+2 duel `gallows_bridges` (level 0, 7 ready, 12 events, 5 hazards): **710 tokens** (≤ 800).
   - Worst case (6 Artificers with blocked LOS and `below` on all 6, synthetic heavy 5+2 book with 7 ready spells, 12 events, 5 hazards): **769 tokens** (3,075 bytes; level 3: `events=6, hazards=3`) (≤ 800).
   - Cascade stress (12 long chain-explosion events, 6 Artificers with blocked LOS + `below`, heavy 5+2 7 ready): **752 tokens** (`compact_artificers=4, events=3, hazards=3`, level 5) (≤ 800).
   - `artificers-cli observe --map drowned_apothecary --seed 7 --detail brief` (turn 1): `1987 chars compact, ~497 tokens (chars/4; target 800)`.
4. **Tactical Bot 7-Slot Play & Timing (`rustc 1.97.1 (8bab26f4f 2026-07-14)`):**
   - `agent::bot::tests::tactical_seven_slot_plan_time_stays_within_four_slot_baseline` (24 Round-2 states across 2 maps × 3 books × 4 seeds, apples-to-apples 4-slot vs 7-slot on identical states):
     - **4-slot baseline:** 1,858 ms total (mean **77.4 ms**)
     - **7-slot SB-2:** 1,664 ms total (mean **69.4 ms**)
     - **Ratio:** **0.896×** (well under the `≤ 1.1×` target in `artificer-spec.md` §6).
   - `harness::bots::tactical_plays_all_7_slots_and_uses_ultimates` (0 invariant violations, 0 rejected inputs, 0 failed steps, replay verified):
     - `Ignis vs Volta`: `Win(A)`, 10 turns, `slot_casts [2, 0, 1, 0, 0, 1, 2]`, `ult_casts [2, 1]`
     - `Volta vs Vial`: `Win(B)`, 7 turns, `slot_casts [0, 0, 1, 2, 1, 1, 2]`, `ult_casts [1, 2]`
     - `Vial vs Ignis`: `Win(B)`, 9 turns, `slot_casts [1, 2, 2, 0, 0, 1, 2]`, `ult_casts [1, 2]`
   - `artificers-cli run --map drowned_apothecary --seed 17 --p1 bot:tactical --p2 bot:tactical --books ignis,volta --quiet`: `team A wins after 10 turns, 5 rounds, 3083 ticks`, `0 failed steps, 0 rejected inputs`, `replay of the log reproduces the trail: yes`.
   - `artificers-cli replay verify tests/replays/*.json`: all 3 golden replays pass (94, 34, 100 samples).

## Combined SB-1 + SB-2 Integration Pass

Merged `main` (`15bf672`, incl. `SB-0`, P0 sprite fix, `QA-Driver`, `Nat-0`, `Nat-2`) and `SB-1` (`6c4b75e`: Neon's final 5+2 starter books, 6 Apex Runes, `BOOK_MAX_PTS = 35`, `arb2.` codec, golden corpus) into `sb2-agent-bot` (`fdecfe4`, `72bc39f`) and resolved all cross-track integration mismatches:

### Integration fixes
- **Slot index alignment for Neon's final 5+2 starter books (`Ignis`, `Volta`, `Vial`):**
  - `crates/agent/tests/agent.rs`: updated `illegal_casts_are_reported_not_sent` and `spell_blast_radius_matches_sim_explosion_radius` for Ignis `Brimstone Mortar` at slot 5 (was slot 3).
  - `crates/harness/tests/match_cli.rs`: updated `r2_causal_status_damage_and_pre_landing_moved_on_m1_log` (Ignis `Powder Brush` slot 3), `q4_3_preview_reports_airburst_at_apex` (Volta `Thunderhead` `--slot 5`), and `q4_7_crater_gunpowder_secondaries_group_consistently` (Ignis `Brimstone Mortar` slot 5).
  - `crates/client/src/elements.rs`: updated `shipped_spellbooks_resolve_to_expected_elements` unit test to Neon's 5-slot standard layout (Ignis `Powder Brush`/`Cinder Mine`/`Brimstone Mortar`, Vial `Pilot Light`/`Miasma Canister`/`Volatile Gel`/`Burrow Acid`, Volta `Gale Saw`/`Thunderhead`).
- **Tactical bot on real 5+2 books + 6 Apex Runes:**
  - `crates/agent/src/bot.rs`: widened `candidates()` proximity tie-break from `80 px` to `512 px` (`s * 128 + (512 - near).max(0) / 8`) so long-reach / cluster / homing Ultimates (`Tempest Apocalypse`, `Maelstrom Sawstorm`, `Acid Monsoon`) shortlist their closest-landing shot instead of tying at 0.
  - Updated `tactical_seven_slot_plan_time_stays_within_four_slot_baseline` to measure both apples-to-apples slot-count scaling (`Parity7`) and real shipped 5+2 books (`Ignis`, `Volta`, `Vial`).
  - `crates/harness/tests/bots.rs`: `tactical_plays_all_7_slots_and_uses_ultimates` exercises 3 seeds (`2, 3, 5`) per starter book pair on `drowned_apothecary`, verifying every book (`Ignis`, `Volta`, `Vial`) casts Ultimates cleanly with 0 violations / 0 rejections / exact replay.
- **`brief` CLI printout budget & `BOOK_MAX_PTS = 35` UI suites & OBS v3 browser callers:**
  - `crates/harness/src/matchcmd.rs`: compacted `Detail::Brief` `YOUR OPTIONS` ready line (`1, 2, 4, 5, 6 [ULT], 7 [ULT]`) and trimmed oldest `facts.events` in `observe_text` when combined header + JSON + options exceeds 800 tokens (3,200 chars).
  - `tests/ui/suite_c_spellforge.json` & `tests/ui/mobile/suite_g_phone_play.json`: updated the Spellforge over-budget assertion for SB-1's `BOOK_MAX_PTS = 35` (`39 / 35` after bumping `wand.0` to 5 pts), keeping all Pass-A `QaId`s and 100% coverage intact until SB-3 lands.
  - `scripts/ui-walk.mjs`, `scripts/int1-duel.js`, `scripts/relay-e2e.mjs`, `scripts/p2p-e2e.mjs`, `crates/client/src/play.rs` (`#[cfg(test)]`), `crates/client/src/relay_e2e.rs` (`#[cfg(test)]`): updated OBS v3 callers from `wizards`/`wands`/`"wand"` to `artificers`/`spells`/`"slot"`.
- **Golden corpus:** `tests/replays/*.json` from SB-1 verified without re-recording (`artificers-cli replay record-corpus` uses `replay.rs`'s scripted bot, not Tactical).

### Combined verification (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)
1. **Brief token budget on Neon's 5+2 books (`agent::agent::brief_observation_budget_on_5_plus_2_and_worst_case`):**
   - 5+2 duel `drowned_apothecary` (level 0): **757 tokens** (≤ 800); `gallows_bridges` (level 0): **750 tokens** (≤ 800).
   - 6-Artificer worst case (synthetic 7×5-module book): **769 tokens** (level 3); cascade stress: **752 tokens** (level 5).
   - `harness::match_cli::observations_stay_within_token_targets`: pass (≤ 800 tokens).
2. **Tactical 7-slot timing & Ultimate play (`rustc 1.97.1 (8bab26f4f 2026-07-14)`):**
   - Apples-to-apples slot scaling (`Parity7`, 12 states): 4-slot **867 ms** (mean **72.3 ms**) vs 7-slot **540 ms** (mean **45.1 ms**), ratio **0.623×** (≤ 1.1×).
   - Shipped 5+2 books (`Ignis`, `Volta`, `Vial`, 12 states): preview grid 4-slot **4.3 ms** vs 7-slot **4.4 ms** (**1.011×**); full 7-slot `plan()` mean **145.8 ms** (dominated by full CA `verify()` replays of 240-cell / 5-copy Ultimates).
   - `harness::bots::tactical_plays_all_7_slots_and_uses_ultimates`: pass, Ultimate totals `[Ignis, Volta, Vial] = [5, 1, 2]` (0 invariant violations, 0 rejected inputs, 0 failed steps, replay match).
3. **Full CI gate (`scripts/ci.sh`, `CI_JOBS=2 NEXTEST_TEST_THREADS=2`):** `=== ci: all green` (exit 0).
   - `fmt`, `check-deps (10 crates)`, `check-wasm-bindgen (0.2.126 / wasm-opt 129)`, `clippy -D warnings` (workspace + `--all-features` + `net` wasm32): all pass (0 warnings).
   - All 9 headless crates + doctests + `net --features wss` + `harness --features online join_e2e` + native `client` (70/70 passed in 6.50s): all pass.
   - `trunk build`: `dist/client-2bc0a811f300bc73_bg.wasm` built cleanly.
   - `scripts/p2p-proof.sh`: `p2p-proof: all green` (20 turns, identical trail `95a82222348aba56`, 0 console errors).
   - `INV-2` (`native` vs `wasm32-wasip1` under `wasmtime`): seeds `1` (`cb7caddf6f5d02e7`), `7` (`6b512b76c0e245b8`), `42` (`7588f19832801630`) and all 3 golden replays (`ignis_v_volta_apothecary` 95 samples `a9b4a19b8a0a8627`, `vial_v_ignis_gallows` 92 samples `37e42b96d98769dd`, `volta_v_vial_v_ignis_apothecary` 100 samples `0a95004326d39e33`) identical.
4. **Browser UI walks (Chromium `--headless=new --mute-audio`):**
   - Desktop `node scripts/ui-walk.mjs` (1280×720): all 7 suites (A–F + F real) PASS; UI-2 coverage **337/337 visible (100%), 236/236 activated (100%)**; **0** layout findings; **0** console errors.
   - Mobile `node scripts/ui-walk.mjs --mobile` (844×390 `CompactTouch`): Suite G (409 steps) + Mobile DOM & Multi-Touch Real Checks PASS; UI-2 coverage **255/255 visible (100%), 160/160 activated (100%)**; **0** layout findings; **0** console errors.

## Notes for PM / Downstream Merges
- **`docs/playtest/rules-primer.md`** (embedded by `artificers-cli match rules` via `include_str!`) is outside SB-2's file ownership; update it in the docs/Pass-B pass so `artificers-cli match rules` documents `artificers`, `spells`, `cast {"slot": 1..=7}`, `--slot`, and Ultimate slots (`6..=7`).
- **SB-3 / `tests/ui/`:** `tests/ui/suite_c_spellforge.json` and `tests/ui/mobile/suite_g_phone_play.json` were minimally updated for SB-1's `BOOK_MAX_PTS = 35` while keeping Pass-A `QaId`s intact; SB-3 will replace those expectations when it lands the 5+2 Forge UI and Pass-B `QaId`s.
- **Note on `cargo nextest` under heavy shared-machine load:** When CPU load is high, default nextest parallelism can trigger the known `relay::e2e` reconnect flake (`6c34a1e`); running with `NEXTEST_TEST_THREADS=2` kept all 9 crates green cleanly.
