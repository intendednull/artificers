# SB-2 handoff: Observation v3, 7-slot CLI/Actions, and Tactical Bot Budget

Branch `sb2-agent-bot` (from `sb0-contract`). Implements **SB-2** per `docs/handoff/artificer-spec.md` (§0, §5, §6, §10, §12) across `crates/agent/` and `crates/harness/`.

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

## What changed

### 1. Observation v3 & `brief` Budget Cascade (`crates/agent/src/obs.rs`)
- Removed SB-0's temporary `#[serde(rename = "wizards")]` and `#[serde(rename = "wands")]` shims on `Observation`: wire JSON now emits `v: 3`, `artificers`, and `spells` (seven flat 1-based slots `1..=7`).
- Added `SpellObs::ult: bool` (`true` for Ultimate slots `6..=7` / internal `5..=6`, omitted when `false` on standard slots `1..=5`).
- Implemented the `Detail::Brief` not-ready elision rule (`artificer-spec.md` §6): at `Detail::Brief`, spells that are not ready (`!ready`, e.g. `cd > 0`) serialise strictly as `{slot, delivery, cd}` while retaining full Rust struct fields for `sp match observe` options formatting; ready spells send full rows (including `modules` and `"ult": true` on Ultimates).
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
- `crates/harness/src/matchcmd.rs`: switched `sp match preview` flag from `--wand` to `--slot` (`1..=7`), updated `USAGE`, `YOUR OPTIONS` (tagging Ultimates `[ULT]` while preserving Q4-4 unambiguous cooldown wording), worked examples (`{"slot": ...}`, `cast {slot: 1-7, ...}`), and preview output (`preview slot N [ULT]`, `artificer W...`).
- `crates/harness/src/join.rs`: updated test URL fixtures from `brimstroke.fly.dev` to `runebreak.fly.dev`.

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
   - `sp observe --map drowned_apothecary --seed 7 --detail brief` (turn 1): `1987 chars compact, ~497 tokens (chars/4; target 800)`.
4. **Tactical Bot 7-Slot Play & Timing (`rustc 1.97.1 (8bab26f4f 2026-07-14)`):**
   - `agent::bot::tests::tactical_seven_slot_plan_time_stays_within_four_slot_baseline` (24 Round-2 states across 2 maps × 3 books × 4 seeds, apples-to-apples 4-slot vs 7-slot on identical states):
     - **4-slot baseline:** 1,858 ms total (mean **77.4 ms**)
     - **7-slot SB-2:** 1,664 ms total (mean **69.4 ms**)
     - **Ratio:** **0.896×** (well under the `≤ 1.1×` target in `artificer-spec.md` §6).
   - `harness::bots::tactical_plays_all_7_slots_and_uses_ultimates` (0 invariant violations, 0 rejected inputs, 0 failed steps, replay verified):
     - `Ignis vs Volta`: `Win(A)`, 10 turns, `slot_casts [2, 0, 1, 0, 0, 1, 2]`, `ult_casts [2, 1]`
     - `Volta vs Vial`: `Win(B)`, 7 turns, `slot_casts [0, 0, 1, 2, 1, 1, 2]`, `ult_casts [1, 2]`
     - `Vial vs Ignis`: `Win(B)`, 9 turns, `slot_casts [1, 2, 2, 0, 0, 1, 2]`, `ult_casts [1, 2]`
   - `sp run --map drowned_apothecary --seed 17 --p1 bot:tactical --p2 bot:tactical --books ignis,volta --quiet`: `team A wins after 10 turns, 5 rounds, 3083 ticks`, `0 failed steps, 0 rejected inputs`, `replay of the log reproduces the trail: yes`.
   - `sp replay verify tests/replays/*.json`: all 3 golden replays pass (94, 34, 100 samples).

## Notes for PM / Downstream Merges
- **`docs/playtest/rules-primer.md`** (embedded by `sp match rules` via `include_str!`) is outside SB-2's file ownership; update it in the docs/Pass-B pass so `sp match rules` documents `artificers`, `spells`, `cast {"slot": 1..=7}`, `--slot`, and Ultimate slots (`6..=7`).
- **Browser bridge / client:** `crates/client/src/play.rs` passes JSON directly to `agent::obs::observe` and `agent::TurnPlan::from_json`, so once SB-2 merges, `window.__runebreak_ui` / browser agent bridge callers will see `OBS_VERSION = 3` (`artificers`/`spells`/`"ult": true`) and must send `{"cast": {"slot": ...}}`.
- **Re-check after SB-1 merges:** Re-run `tactical_plays_all_7_slots_and_uses_ultimates` and `tactical_seven_slot_plan_time_stays_within_four_slot_baseline` once SB-1 replaces the padded starter books with Neon's final 5+2 books and 6 Ultimate modules.
