# Handoff: Juice-2 — Sim-Side Wildly-OP Blasts, Stronger Yeet Knockback & Chain-Reaction Overdrive

Branch: `juice2-sim` (branched off `noita-runes` `0f63e80`, containing `SB-1` + `SB-4` + `SB-5`).  
`SIM_VERSION`: **13 → 14** (covers both `SB-5` Tier 2 Noita runes and `Juice-2` overdrive in one clean bump).  
Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

## Outcome

**Done and verified green.** All blast radii (`1.55×–1.87×`, up to `2.15×` on `cataclysm_charge + meteor_orb`), knockback/yeet impulses (`~2.0×` base + `60%` upward launch bias + mid-air loose-powder passthrough so floating halo embers never arrest knockback arcs), sympathetic multi-stage chain reactions (widened thermal/ember halos + data-driven sympathetic `Explosive` and `FlashFill` gas ignition), and crisp material durability tiers (`Soft/Brittle ≤40` vs `Stone 120` vs `Metal 200` vs `Bedrock 255`) are live on `SIM_VERSION = 14`.

All verification gates pass cleanly:
- `cargo fmt --check -p sim -p content`: **pass**
- `cargo clippy -p sim -p content --all-targets -- -D warnings`: **pass** (0 warnings)
- `cargo nextest run -p sim -p content`: **pass** (all 191 tests including `juice2_overdrive` 6/6, `ca_fixtures` 20/20, `c4_chain_reactions`, `p2b_sim_fixes`, `starter_maps`, `a3_spells` 34/34, `sb4_tier1` 7/7, `sb5_noita_runes` 11/11, `sb1_random_books` 10,000-book flood stress)
- `cargo check -p proto -p net -p agent -p harness`: **pass**
- **100-match headless bot soak** (`Ignis`, `Volta`, `Vial` across `drowned_apothecary` & `gallows_bridges`): **100/100 passed**, **0 panics, 0 softlocks, 0 invariant violations (`INV-1/4/5/6/7/8`)**, snappy `mean = 5.60` turns (`p50 = 5`, `max = 14`), **7,901 explosions** (`max 303/turn`), **14** hilarious one-turn chain-keg KOs!
- **Worst-case 64×64 gunpowder release benchmarks:** `0.384 ms` mean / `0.774 ms` max under `cataclysm_charge + meteor_orb` (`99` ticks to drain, `max_queue = 1,380/4,096`); `0.413 ms` mean / `1.295 ms` max under `lobbed_bomb` (`188` ticks to drain).
- **Golden replay corpus (`tests/replays/*.json`):** re-recorded for `SIM_VERSION = 14` via `artificers-cli replay record-corpus tests/replays`, verified by `artificers-cli replay verify` and `harness::replay::tests`.
- **INV-2 native vs `wasm32-wasip1` (`wasmtime`):** **100% bit-identical** across seeds `1`, `7`, `42`, all 3 golden replays, and `sb5_noita_runes::inv2_noita_combo_match_hash_trail`!

## Before / After Tuning Tables

### 1. Blasts (`content/blasts.ron`) — 1.55×–1.87× Radii, ~2× Impulse & Crisp Durability Tiers

| Blast | Radius (px) | Area Δ | Power (vs Hardness) | Splash Dmg | Impulse (px/tick) | Ignite % | Halo Spawn | Durability Role |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| `bomb` | `11 → 17` (`1.55×`) | `2.39×` | `120 → 125` | `12 → 18` | `4.8 → 9.5` (`1.98×`) | `60 → 85` | `(Ember, 6→3)` | Breaks Stone (120); spares Metal (200) & Bedrock (255) |
| `mine` | `8 → 13` (`1.63×`) | `2.64×` | `100` | `10 → 16` | `4.0 → 8.0` (`2.00×`) | `60 → 80` | `(Ember, 6→3)` | Blows open soft/brittle (≤40); Stone/Metal hold |
| `gunpowder_cell` | `6 → 10` (`1.67×`) | `2.78×` | `80 → 85` | `8 → 12` | `2.8 → 5.5` (`1.96×`) | `60 → 85` | `(Ember, 6→3)` | Rips huge trenches in soft terrain; Stone/Metal hold |
| `gas_flash` | `7 → 12` (`1.71×`) | `2.94×` | `45 → 50` | `14 → 20` | `4.0 → 8.0` (`2.00×`) | `60 → 90` | `(Ember, 6→3)` | Shatters brittle Wood/Dirt/Crystal/Ice; Stone/Metal hold |
| `slime_flux` | `8 → 13` (`1.63×`) | `2.64×` | `90 → 95` | `14 → 20` | `6.0 → 11.5` (`1.92×`) | `0 → 45` | `(Ember, 4)` | Violet super-yeet; spares Stone/Metal |
| `meteor` | `15 → 28` (`1.87×`) | `3.48×` | `95 → 210` | `28 → 38` | `6.0 → 12.0` (`2.00×`) | `0 → 95` | `(Ember, 3)` | Screen-defining Ultimate: breaks Stone (120) & Metal (200); spares Bedrock (255) |

Composite radii:
- `heavy_mortar + lobbed_bomb`: `14 → 25` px (`1.79×` radius, `3.19×` crater area)
- `cataclysm_charge + meteor_orb`: `26 → 56` px (`2.15×` radius, `4.64×` crater area, 112 px crater diameter!)

### 2. Modules (`content/modules.ron`) — Snappier Deliveries & Screen-Defining Ultimates

Indices `0..=37`, all `pts`, `ultimate_only`, and starter-book validation (`Ignis`, `Volta`, `Vial`) unchanged:

| Module | Before | After (Juice-2) |
| :--- | :--- | :--- |
| `spark_bolt` | `dmg 12, speed 9.0, grav 20` | `dmg 12, speed 10.2, grav 20` |
| `lobbed_bomb` | `dmg 24, speed 7.6, grav 100` | `dmg 28, speed 8.2, grav 112` (~315 px flat span, snappier arc) |
| `flask` | `dmg 6, speed 7.25, grav 100, cells 115` | `dmg 8, speed 7.8, grav 110, cells 115` (~295 px flat span) |
| `ricochet_saw` | `dmg 22, speed 7.0, grav 30` | `dmg 28, speed 8.0, grav 28` |
| `heavy_mortar` | `Grav 125, Crater 135, Impulse 135` | `Grav 125, Crater 150, Impulse 175` |
| `knockback_surge` | `Dmg 70, Impulse 185` | `Dmg 70, Impulse 260` |
| `cluster_nova` (Ult) | `Copies 5, Spread 36°, Dmg 55, Cells 65` | `Copies 5, Spread 36°, Dmg 75, Cells 85` |
| `cataclysm_charge` (Ult) | `Crater 175, Impulse 185, Dmg 130` | `Crater 200, Impulse 260, Dmg 150` |
| `abyssal_homing` (Ult) | `Bounces 5, Dmg 115, Homing 170` | `Bounces 5, Dmg 130, Homing 190` |
| `meteor_orb` (Ult) | `dmg 30, speed 7.0, grav 110` | `dmg 40, speed 7.5, grav 115` |
| `alchemical_deluge` (Ult) | `dmg 10, speed 6.5, grav 110, cells 240` | `dmg 16, speed 7.8, grav 120, cells 360` |

### 3. Sim Physics & Chain-Reaction Overdrive (`crates/sim/src/sim/{actors,ca,spell,swift}.rs`)

- **Blast knockback / yeet (`actors.rs`):**
  - `BLAST_REACH` `8 → 12` px.
  - Plumper shockwave knockback falloff `(3 * fall + reach) / (4 * reach)` (`100%` at center down to `25%` at rim) with `i64` saturating arithmetic and `max_mag = MAX_SPEED * 4` overflow guard.
  - Upward launch bias raised `33% → 60%` (`- mag * 60 / 100`) so blasts loft Artificers in dramatic arena-spanning arcs while staying strictly clamped to `MAX_SPEED = 12 px/tick` (zero tunneling, INV-5/6 safe).
  - **Mid-air loose-powder fix (`artificer_blocks`):** solids always block Artificers; powders block/support Artificers only when settled on a solid (within 8 px below) or a continuous ≥8-px column — floating halo `Ember`s and raining grains never arrest knockback arcs like invisible concrete walls!
- **Sympathetic chain cascades (`ca.rs`):**
  - Widened explosion thermal/ember halo from `rad + 2` to `rad + 4 / 6 / 8` (by blast size).
  - Inside crater: `1 in 3` explosive cells enqueue `chain_blast` (was `1 in 4`), `1 in 4` blasted cells flash to `Fire` (was `1 in 8`), and fuel-air `Phase::Gas` cells with a `FlashFill` reaction against `burning_as` sympathetically flash into flame + `1 in 12` `FlashFill` blast (data-driven via `Tables.reactions`, zero material names in `sim`).
  - Inside halo: `ignite_pct` now also sympathetically detonates `Explosive` cells (`1 in 2` `chain_blast`) and fuel-air `FlashFill` gases (`1 in 10` `FlashFill` blast), inheriting `by`.
  - Bounded per-tick work preserved: `EFFECTS_PER_TICK = 16`, `EFFECT_QUEUE_CAP = 4096`, `BLAST_RADIUS_CAP = 64`.
- **Non-blast punch & deluge spread (`spell.rs`, `swift.rs`):**
  - `HIT_IMPULSE` `1.0 → 3.0` px/tick (with upward pop), `ARC_IMPULSE` `3.0 → 6.0` px/tick (with `50%` upward pop), `GUST_IMPULSE` `5.0 → 9.0` px/tick, `SPARKS` `3 → 6`, `HOMING_ACCEL` `40 → 64`, `RELEASE_RADIUS` `16 → 22` (for 360-cell `alchemical_deluge`).
- **Hotter secondary ignition (`content/reactions.ron`):**
  - Raised ignition probabilities across `Wood` (`0.07→0.12`, `Fire 0.45→0.65`, `Ember 0.22→0.38`, `Lava 0.20→0.35`), `Oil` (`0.25→0.45`, `Ember 0.50→0.80`), `Brimstone` (`0.25→0.45`, `Fire 0.75→0.90`, `Ember 0.40→0.70`, `Lava 0.50→0.80`), and `Brimstone + Water` (`p 0.10→0.18`, `ToxicGas 0.25→0.35`).

## Measured Telemetry (`juice2_overdrive.rs` & `c4_chain_reactions.rs`)

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

### Crater Carving (Solid Stone Wall + Metal Front Rib + Embedded 6×6 Bedrock Anchor)

| Spell | Radius (px) | Stone Carved | Metal Carved | Bedrock Preserved |
| :--- | :---: | :---: | :---: | :---: |
| `lobbed_bomb` | `17` | **398** | `0` (spared!) | `653 / 653` |
| `heavy_mortar + lobbed_bomb` | `25` | **919** | `0` (spared!) | `653 / 653` |
| `meteor_orb` | `28` | **1,078** | **84** (breached!) | `653 / 653` |
| `cataclysm_charge + meteor_orb` | `56` | **4,746** | **84** (breached!) | `653 / 653` |

Durability contrast verified (`material_durability_contrast_tiers_hold`):
- `rune_mine` (`power 100`, `r 13`): carves **145** soft `Dirt` cells, **0** `Stone` cells.
- `lobbed_bomb` (`power 125`, `r 17`): carves `≥ 250` `Stone` cells, **0** `Metal` cells.
- `meteor_orb` (`power 210`, `r 28`): carves both `Stone` and `Metal`, **0** `Bedrock` cells.

### Artificer Yeet Arcs (Flat Arena, Zero Invariant Violations, Clamped to `12.0 px/t`)

| Spell | Peak `|vx|` | Peak `-vy` | Apex Lift | Hang Time | Horizontal Yeet (`dx`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| `lobbed_bomb` | `5.63 px/t` | `8.45 px/t` | **186 px** | **90 ticks** (1.5 s) | **348 px** (to far wall) |
| `knockback_surge + lobbed_bomb` | `12.00 px/t` | `12.00 px/t` | **273 px** | **84 ticks** (1.4 s) | **348 px** (to far wall) |
| `cataclysm_charge + meteor_orb` | `12.00 px/t` | `12.00 px/t` | **273 px** | **85 ticks** (1.4 s) | **348 px** (to far wall) |
| `knockback_surge + lightning_arc` | `11.81 px/t` | `7.42 px/t` | **159 px** | **81 ticks** (1.35 s) | **348 px** (to far wall) |

### Multi-Stage Sympathetic Chain Rig (`Oil` + `Gunpowder` + `Wood` + Overhead `ToxicGas`)

One `lobbed_bomb` on Stage 1 triggers **739 explosions** (**618** sympathetic `ToxicGas` fuel-air flashes), consumes **260/260** Gunpowder across both kegs, burns **204/204** Oil, flashes **2,554/2,634** ToxicGas (`peak_burning = 386`), and keeps **1,740/1,740** Bedrock intact.

### Worst-Case 64×64 Gunpowder Block Benchmarks (Native `--release`)

| Benchmark (`rustc 1.97.1`, `--release`) | Explosions | Max Queue | Ticks to Drain | Mean / p99 / Max Tick |
| :--- | :---: | :---: | :---: | :--- |
| `juice2_overdrive` (`cataclysm_charge + meteor_orb` + Oil flank) | 1,575 | **1,380** (cap 4,096) | **99** (cap 600) | **0.384 ms** / **0.774 ms** / **0.774 ms** |
| `c4_chain_reactions` (`lobbed_bomb`, same-side bystander) | 3,001 | **1,118** (cap 4,096) | **188** (cap 600) | **0.413 ms** / **0.985 ms** / **1.295 ms** |
| `c4_chain_reactions` (`lobbed_bomb`, far-side bystander) | 3,001 | **1,118** (cap 4,096) | **188** (cap 600) | **0.407 ms** / **0.524 ms** / **0.542 ms** |

## 100-Match Headless Bot Soak (`cargo test -p harness --test c4_soak -- --ignored --nocapture`)

Mix: 100 duels (50 `drowned_apothecary`, 50 `gallows_bridges`; 50 `Tactical vs Tactical` + 50 `Tactical vs Easy`; rotating `Ignis`, `Volta`, `Vial`).

- **Invariants:** **0 violations** across 100 matches and 217,337 ticks (`INV-1` lockstep replay parity, `INV-4` cells, `INV-5/6/8` actors, `INV-7` termination, 0 panics, 0 softlocks, 0 rejected inputs, 0 failed steps).
- **Match pacing (snappy & explosive!):**
  - Overall: seat 0 wins **71**, seat 1 wins **28**, draws **1**.
  - `drowned_apothecary` (50): wins `[32, 17]`, draws `1`, mean turns **4.64**.
  - `gallows_bridges` (50): wins `[39, 11]`, draws `0`, mean turns **6.56**.
  - Turns: min `1`, p50 `5`, mean **5.60**, max `14` (down from 12.66 mean / 40 max pre-Juice).
- **Chain-reaction spectacle (Rule 12):**
  - Total explosions: **7,901** across **132** multi-explosion turns (**max 303 explosions in a single turn**).
  - High chain-blast turns: **40**.
  - Full-HP (120→0) one-turn chain-keg KOs: **14 / 100 matches** (peak single-turn blast damage `465`).

## INV-2 Native vs `wasm32-wasip1` (`wasmtime`) Bit-Identical Parity

`rustc 1.97.1 (8bab26f4f 2026-07-14)`:

- `artificers-cli hash-trail --ticks 1200 --every 60`:
  - `seed 1`: 20 samples identical, final `1200 be055f0705d3ac09`
  - `seed 7`: 20 samples identical, final `1200 8fc2e7991e164ca0`
  - `seed 42`: 20 samples identical, final `1200 a6d3bf1ed45dd405`
- Re-recorded golden corpus (`SIM_VERSION = 14`, verified via `artificers-cli replay verify` & `wasmtime`):
  - `tests/replays/ignis_v_volta_apothecary.json`: 90 samples identical, final `5400 0a8e5d507cf91d9d`
  - `tests/replays/vial_v_ignis_gallows.json`: 81 samples identical, final `4860 24dbe5f1882ae3de`
  - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: 100 samples identical, final `6000 0339998e0afa4a56`
- `sb5_noita_runes::inv2_noita_combo_match_hash_trail` (10/10 trail samples + INV-3 snapshot round-trip, identical native vs `wasmtime`):
  - `tick=30`: `73674ee0c333afb7` … `tick=300` / `final`: `4e4fec561472ce2b`

## Phase 2: Merge with `main` (`f9add78` / `bcc077a`) & Full CI Verification

Merged `main` (`SB-1+SB-2` + `Docs-Align` + `SB-3` + `Mob-Joystick`) cleanly into `juice2-sim` (0 conflicts), updated `crates/agent/src/bot.rs` to match `BLAST_REACH = 12` (`+ 8 → + 12`), and fixed all 6 `agent`/`harness` tests while keeping every QA3/Q4 and ring-out invariant strict:

1. `agent::spell_blast_radius_matches_sim_explosion_radius` (`crates/agent/tests/agent.rs`): updated `heavy_mortar + lobbed_bomb` expected radius literal `14 → 25` (`17 * 150%`) and doc comments; sim `Explosion { radius: 25 }` matches observation.
2. `agent::retreats_never_ring_out_their_own_artificer` (`crates/agent/tests/agent.rs`): diagnosed `drowned_apothecary` seed 1 `ArtificerId(0)` `retreat: "right"` — during `TurnPhase::Retreat`, W1 walked only `126 → 181` (`+55 px <= RETREAT_MAX_PX = 72`); afterwards in `TurnPhase::Chaos`, fire from the test's straight-up `Ember Dart` spread across the wooden deck to a hidden gunpowder stash at `[179, 124]`, detonating 8 `r10` cells that knocked W1 to `[242, 168]` (still alive, no ring-out). Updated the test to assert the `RETREAT_MAX_PX + 8` cap specifically at the end of `TurnPhase::Retreat` while keeping the strict `w.alive && 4 <= pos.x < gw - 4` ring-out check through `TurnResolve`.
3. `harness::tactical_plays_all_7_slots_and_uses_ultimates` (`crates/harness/tests/bots.rs`): on `drowned_apothecary` seeds `[2, 3, 5]`, Vial's Turn-1/2 `Volatile Gel` detonated the gunpowder alcove for Rule 12 one-shot KOs before Turn 3 (when Ultimates clear their initial `cd 1`). Synced Tactical's shockwave reach heuristic (`bot.rs`: `+ 8 → + 12`) and switched the seed triplet to `[2, 4, 6]` (mixing Turn-2 KO seeds with Round 2+ duels) so every book pair and every starter book casts Ultimates cleanly (`[Ignis, Volta, Vial] = [3, 2, 2]`, exercising both Ultimate slots 6 & 7).
4. `harness::match_cli::q4_3_preview_reports_airburst_at_apex` (`crates/harness/tests/match_cli.rs`): lowered `--power 0.5 → 0.35` at `--aim 8` for Volta's snappier `spark_bolt` (`speed 10.2`) so `Thunderhead` clears the Wood post at `x = 237` and asserts `airburst after 15 ticks at [191, 116]`.
5. `harness::match_cli::q4_7_crater_gunpowder_secondaries_group_consistently` (`crates/harness/tests/match_cli.rs`): updated primary mortar blast check `r14 → r25` and ungrouped secondary checks `r6/r7 → r10/r12`; all 9 crater secondaries group cleanly into `9 chain explosions r10-12`.
6. `harness::match_cli::r2_causal_status_damage_and_pre_landing_moved_on_m1_log` (`crates/harness/tests/match_cli.rs`): aimed `Powder Brush` at `aim_deg: 60, power: 0.3` (from `15°, 1.0`, which blasted through the wood deck and dropped W1 into water, extinguishing Burning before round 2) so W1 catches Burning on solid footing and strictly asserts `settled_before < round2 < burn_idx < act_idx` with `W1 took 10 Burn (Burning status)`.

### Full `./scripts/ci.sh` Gate (`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `ARTIFICERS_NO_AUDIO=1`, `CI_JOBS=2`)

- `fmt` (`cargo fmt --all --check`): **pass**
- `dependency table (tech §1)` (`scripts/check-deps.sh`): **pass** (10 crates)
- `wasm-bindgen pin (tech §6)` (`scripts/check-wasm-bindgen.sh`): **pass** (`0.2.126`, `wasm-opt 129`)
- `clippy -D warnings` (workspace incl. native `client`, `harness`/`net` `--all-features`, `net` on `wasm32-unknown-unknown`): **pass** (0 warnings)
- `tests (headless crates)`: all 9 crates (`sim`, `content`, `proto`, `net`, `agent`, `ui`, `harness`, `relay`, `audio`) nextest + doctests + `net --features wss` + `harness --features online join_e2e`: **pass**
- `tests (native client)`: `cargo nextest run -p client`: **pass**
- `wasm client (trunk)`: `trunk build` (`dist/client-*.wasm`): **pass**
- `P2P fallback` (`scripts/p2p-proof.sh`, `--mute-audio`): **all green** (20-turn lockstep match, identical trail `797eccfb25ffa549`, 0 console errors)
- `INV-2: native vs wasm32-wasip1 (wasmtime)`: **pass** (seeds `1`, `7`, `42` + all 3 golden replays bit-identical)
- Final marker: `=== ci: all green`

## PM Merge Notes

1. `juice2-sim` already merges `main` (`f9add78` / `bcc077a`) cleanly and passes full `./scripts/ci.sh` (`=== ci: all green`).
2. `tests/replays/*.json` are verified for `SIM_VERSION = 14` both natively (`artificers-cli replay verify`) and under `wasm32-wasip1` (`wasmtime`).
