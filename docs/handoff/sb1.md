# SB-1 handoff: 5+2 sim rules, Apex Runes, starter books, `arb2.` codec & golden corpus

Branch `sb1-sim-content` (from `sb0-contract` `c2a5d68`). Implements **SB-1** per
`docs/handoff/artificer-spec.md` (§0–§5, §9, §10, §12) and `docs/handoff/items-spec.md` (§1).

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`. `SIM_VERSION` remains `13` (as set by SB-0).

## What changed

### 1. `crates/sim` — 5+2 budget, `Copies=5`, `DIRECT_CAP` 45/65, saturating math & top-edge unstick
- **`crates/sim/src/spellbook.rs`:**
  - Raised `BOOK_MAX_PTS` from `28` → **`35`** (five standard slots total ≤ 35; each Ultimate ≤ 20; no whole-book cap; `NoZeroCdSpell` requires ≥ 1 standard slot with `spell_cooldown(pts, false) == 0`; `ultimate_only` modules rejected in standard slots `0..=4` with `UltimateOnlyInStandardSlot`).
  - Confirmed `spell_cooldown(pts, ultimate)` (Standard: 1–4→0, 5–6→1, 7–8→2, 9–10→3; Ultimate: ≤10→3, 11–15→4, 16–20→5) and Q4-1 round-1 opening lockout (every spell with base CD ≥ 3 — including all Ultimates — opens at `cd = 1` in non-Sandbox matches, `0` in Sandbox).
- **`crates/sim/src/sim/spell.rs`:**
  - Raised `Copies` clamp from `3` → **`5`** (`MAX_COPIES = 5`), non-multiplying (later `Copies` replaces earlier).
  - Added `ULTIMATE_DIRECT_CAP = 65` alongside `DIRECT_CAP = 45` (`compile(t, wand, ultimate)` applies the slot's cap to root and triggered payload casts alike; 5-copy Ultimate deals `65 / 5 = 13` direct damage per copy).
  - Converted stacked `*Pct` modifier arithmetic in `compile` to saturating multiplication (`saturating_mul`) and widened gravity/wind/impulse velocity math in `advance`, `direct_hit`, and `arc` to `i64` before clamping to `MAX_SPEED` (zero overflow under arbitrary stacked Ultimate multipliers).
- **`crates/sim/src/sim/ca.rs` & `crates/sim/src/sim/actors.rs`:**
  - `scaled_radius` uses `saturating_mul`; `blast_actors` computes impulse in `i64` before clamping to `MAX_SPEED`.
  - **INV-6 fix discovered by the 10k-book flood stress test:** added a bounded downward fallback in `Sim::unstick` when upward/sideways-up searches fail (e.g., solid `Stone`/`Ice` crust forming across `y = 0..ARTIFICER_H` while an Artificer is pushed against the top edge `py = 0`), with permanent regression test `sim::tests::unstick_escapes_downward_when_pinned_at_top_edge`.

### 2. `content/` — 6 locked Apex Runes, `meteor` blast & Neon's 5+2 starter books
- **`content/blasts.ron`:** appended `meteor` (`radius: 15, power: 95, damage: 28, impulse: 6.0`).
- **`content/modules.ron`:** preserved indices `0..=19` untouched and appended the 6 locked `ultimate_only: true` Apex Runes at indices `20..=25`:
  - `20`: `cluster_nova` (Modifier, 4 pts: `Copies(5), SpreadDeg(36), DamagePct(55), CellsPct(65)`)
  - `21`: `cataclysm_charge` (Modifier, 4 pts: `CraterPct(175), ImpulsePct(185), DamagePct(130)`)
  - `22`: `abyssal_homing` (Modifier, 3 pts: `Bounces(5), DamagePct(115), Homing(radius: 170)`)
  - `23`: `brimstone_wake` (Modifier, 3 pts: `Material([Lava, Acid, Gunpowder, Oil, Fire]), [Trail, Dig]`)
  - `24`: `meteor_orb` (Delivery(Lob), 4 pts: `damage: 30, speed: 7.0, gravity_pct: 110, wind_pct: 40, blast: "meteor", bounces: 0`)
  - `25`: `alchemical_deluge` (Delivery(Flask), 4 pts: `Material([Water, Oil, Acid, Lava, Brimstone, Gunpowder, ArcaneFlux, HexOoze]), damage: 10, speed: 6.5, gravity_pct: 110, wind_pct: 80, cells: 240`)
  - Verified all three formerly-unchecked §3 points: `alchemical_deluge[Lava]` compiles and releases Lava; `brimstone_wake` runs `Trail` + `Dig` together on one module; `cluster_nova` + `lightning_arc` fans 5 `Arc` copies.
  - Verified Fable's `Cinder Mine` open check: `step_mine` calls `fire_child` on detonation, so `[bouncy, rune_mine, on_impact, spark_bolt]` fires its `spark_bolt` payload on mine detonation (`a3_spells::ignis_cinder_mine_sticks_detonates_and_fires_on_impact_spark`).
- **`content/spellbooks/{ignis,volta,vial}.ron`:** replaced SB-0 placeholders with Neon's locked 5+2 books:
  - **Ignis** (`28/35`, `gust_wave`): Ember Dart (3/0), Oil Pitcher (3/0), **Powder Brush** (7/2, renamed from Napalm Brush, Gunpowder chain), Cinder Mine (6/1), Brimstone Mortar (9/3) + U1 Hellfire Deluge (14/4), U2 Powder Keg Barrage (11/4).
  - **Volta** (`27/35`, `blink_step`): Frost Prism (3/0), Rainmaker (5/1), Chain Bolt (5/1), Gale Saw (4/0), Thunderhead (10/3) + U1 Tempest Apocalypse (17/5), U2 Maelstrom Sawstorm (14/4).
  - **Vial** (`24/35`, `cleanse_splash`): Floor-Eater (2/0), Pilot Light (2/0), Miasma Canister (5/1), Volatile Gel (6/1), Burrow Acid (9/3) + U1 Acid Monsoon (12/4), U2 Hex Cataclysm (14/4).

### 3. `crates/content/src/share.rs` — Unified `arb2.` spellbook codec
- Implemented single canonical byte form: `SPELLBOOK_FORMAT = 2`, `SPELLBOOK_PREFIX = "arb2"`, `spellbook_bytes(book) -> Vec<u8>` (`[2] ++ postcard(Spellbook)`), and `spellbook_from_bytes(bytes, tables) -> Result<Spellbook, SpellbookCodeError>` (bounded ≤ 4 KiB, exact postcard with no trailing bytes, name 1–20 chars, `validate_spellbook`).
- Centralized format-byte dispatch in `decode_format_body(format, body)` so future formats (e.g. format 3 painted items, `items-spec.md` §1) can up-convert earlier formats losslessly in one place.
- Replaced base64+deflate spellbook encoding in `spellbook_code` / `decode_spellbook_code` with `arb2.<lowercase hex>` (whitespace ignored, prefix/hex case-insensitive, bounded at 8 KiB text before hex-decoding).
- Added `SpellbookCodeError::OldFormat` (`ui_id() == "err.import.old_spellbook"`) for any `bsb<digits>.` prefix (`bsb1.`, `bsb2.`, etc.); `Malformed` and `Invalid` map to `"err.import.invalid_spellbook"`.
- Re-exported `SPELLBOOK_FORMAT`, `SPELLBOOK_PREFIX`, `spellbook_bytes`, `spellbook_from_bytes`, `spellbook_code`, `decode_spellbook_code`, `SpellbookCodeError` from `crates/content/src/lib.rs`.
- Updated **only lines 529–583** of `crates/content/src/ugc_tests.rs` (per Lead's Codec-1 split; lines 1–528 and 584–760 untouched).

### 4. Tests & Golden Replay Corpus
- Added `crates/content/tests/sb1_random_books.rs` (`artificer-spec.md` §5): 10 000 seeded random legal 5+2 books (70 000 casts) plus 6 extreme stacked-Ultimate stress combos and all 3 shipped starter books in the flood scene.
- Added scenario tests in `crates/content/tests/a3_spells.rs` for `Cinder Mine`, `Gale Saw`, `Burrow Acid`, all 6 shipped Ultimates, and `brimstone_wake`, and updated `preview_matches_real_flight_for_every_shipped_spell` to stop comparing after a sibling copy in a multi-copy fan impacts/blasts the world.
- Re-recorded `tests/replays/{ignis_v_volta_apothecary,vial_v_ignis_gallows,volta_v_vial_v_ignis_apothecary}.json` on `SIM_VERSION = 13`.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

- `cargo fmt --check -p sim -p content`: **pass** (exit 0).
- `cargo clippy -j 2 -p sim -p content --all-targets -- -D warnings`: **pass** (exit 0, 0 warnings).
- `cargo test -j 2 --doc -p sim -p content`: **pass** (1 passed, 0 failed).
- `cargo nextest run -j 2 -p sim -p content`: **pass** (exit 0, all `sim` + `content` tests including `sb1_random_books`).
- `cargo test -p content --test sb1_random_books -- --nocapture`:
  - `SB-1 random-book flood stress: books=10000, random_casts=70000, 512x288_flood(casts=483, ticks=1020, peak_bodies=76/256, worst_tick_us=16777), 224x128_flood(casts=69580, ticks=83394, peak_bodies=52/256, worst_tick_us=23790)` (finished in 52.75 s under shared host load ~14; 0 panics, 0 overflows with `overflow-checks = true`, 0 invariant violations; peak body count **76 / 256** even under simultaneous 5×5 extreme Ultimates).
- `cargo check -p proto -p net -p agent -p harness`: **pass** (exit 0, 0 warnings).
- `artificers-cli replay record-corpus tests/replays && artificers-cli replay verify tests/replays/*.json`:
  - `pass tests/replays/ignis_v_volta_apothecary.json (95 samples)` (casts U1 & U2)
  - `pass tests/replays/vial_v_ignis_gallows.json (92 samples)` (casts U1 ×3 & U2 ×2)
  - `pass tests/replays/volta_v_vial_v_ignis_apothecary.json (100 samples)` (casts U2 ×4)
- INV-2 native vs `wasm32-wasip1` (`wasmtime`):
  - `seed 1: 20 samples identical, final 1200 cb7caddf6f5d02e7`
  - `seed 7: 20 samples identical, final 1200 6b512b76c0e245b8`
  - `seed 42: 20 samples identical, final 1200 7588f19832801630`
  - `tests/replays/ignis_v_volta_apothecary.json: 95 samples identical, final 5700 a9b4a19b8a0a8627`
  - `tests/replays/vial_v_ignis_gallows.json: 92 samples identical, final 5520 37e42b96d98769dd`
  - `tests/replays/volta_v_vial_v_ignis_apothecary.json: 100 samples identical, final 6000 0a95004326d39e33`

## Notes for parallel tracks / PM merge

- **SB-3 (`ui`/`client`):**
  - Switch `ui::docs::book_code` / `parse_book_code` to call `content::spellbook_code` / `content::decode_spellbook_code` (and delete `BOOK_CODE = "bsb1"`). `SpellbookCodeError::OldFormat.ui_id()` returns `"err.import.old_spellbook"` for any `bsb<digits>.` input.
  - Note starter book slot shifts when merging with `crates/client/src/elements.rs` and UI tests: Ignis `Powder Brush` is now slot 2 (index 2), `Cinder Mine` slot 3, `Brimstone Mortar` slot 4; Volta `Gale Saw` slot 3, `Thunderhead` slot 4; Vial `Pilot Light` slot 1, `Miasma Canister` slot 2, `Volatile Gel` slot 3, `Burrow Acid` slot 4.
- **SB-2 (`agent`/`harness`):**
  - Golden replays in `tests/replays/*.json` are re-recorded for SB-1's starter books and `SIM_VERSION = 13`; if SB-2's Tactical bot changes shot selection (angle thinning / shortlist), re-record `tests/replays/*.json` once after SB-1 + SB-2 merge.
  - `crates/harness/tests/match_cli.rs` (if it references Ignis Powder Brush / slot indices) should be checked for slot 2 (was 3) at merge time.
- **Codec-1:** Only lines 529–583 of `crates/content/src/ugc_tests.rs` were updated; lines 1–528 and 584–760 were untouched, and `pub(crate)` helpers (`deflate`, `inflate`, `b64_encode`, `b64_decode`, `to_postcard`, `from_postcard_exact`) in `crates/content/src/share.rs` remain intact for `skin.rs` and `level.rs`.
- **Prof-1:** Use `content::spellbook_bytes` and `content::spellbook_from_bytes` (`SPELLBOOK_FORMAT = 2`) for spellbook `Item` storage.
