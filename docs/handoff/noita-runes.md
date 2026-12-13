# Noita-Runes Handoff (`SB-4` Tier 1 + `SB-5` Tier 2)

Branch `noita-runes` (from `SB-1` `1318393`). Implements `docs/handoff/artificer-spec.md` §14.1 (`SB-4` Tier 1) and §14.2 (`SB-5` Tier 2) in two clean commits.

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

> **PM merge note (`SIM_VERSION`):** `SIM_VERSION` is intentionally left at `13` on this branch so PM can bump `SIM_VERSION` once when merging `SB-5` alongside/after `Lives-1` (and re-record `tests/replays/*.json` once at that merge). Commit 1 (`SB-4`) is pure data (`content/modules.ron` + tests) with zero sim changes and cherry-picks cleanly onto `SIM 13`.

## Commit 1: `SB-4` Tier 1 — Pure Data Appends (`26..=31`)

Preserved `content/modules.ron` indices `0..=25` untouched and appended `26..=31` verbatim per `artificer-spec.md` §14.1:

| Index | Id | Kind | Pts | Ultimate-only | Definition |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 26 | `short_fuse` | `Trigger(Timer(ticks: 30))` | 1 | no | 0.5 s short fuse |
| 27 | `rail_lens` | `Modifier` | 2 | no | `GravityPct(10), DamagePct(120)` |
| 28 | `twin_fork` | `Modifier` | 2 | no | `Copies(2), SpreadDeg(44), DamagePct(75), CellsPct(75)` |
| 29 | `float_rune` | `Modifier` | 1 | no | `GravityPct(0), Bounces(2)` |
| 30 | `abyssal_drill` | `Delivery(Drill)` | 4 | yes | `stats: (damage: 14, range: 150)` |
| 31 | `starburst_ring` | `Modifier` | 4 | yes | `Copies(5), SpreadDeg(288), DamagePct(60), CellsPct(70)` (72° radial ring) |

Tests: `crates/content/tests/sb4_tier1.rs` (7 tests verifying indices, `ultimate_only`/budget validation, `short_fuse` 30-tick detonation, `rail_lens` arc flattening + damage boost, `twin_fork` symmetric 44° split, `float_rune` weightless flight + 2 bounces, `abyssal_drill` 150 px Stone bore, and `starburst_ring` 5-fold 72° radial symmetry).

## Commit 2: `SB-5` Tier 2 — Small-Primitive Sim Multipliers (`32..=37`)

Appended `content/modules.ron` indices `32..=37` per `artificer-spec.md` §14.2:

| Index | Id | Kind | Pts | Ultimate-only | Definition |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 32 | `on_bounce` | `Trigger(OnBounce)` | 2 | no | 5 locked rules below |
| 33 | `phase_step` | `Modifier` | 2 | no | `behaviours: [PhaseStep(distance: 48)]` |
| 34 | `boomerang` | `Modifier` | 2 | no | `behaviours: [Boomerang]` |
| 35 | `transmute_orb` | `Delivery(Transmute)` | 4 | yes | `param: Material([Gunpowder, Oil, Acid, Lava, Water, Ice, Slime, HexOoze, Brimstone])`, `stats: (damage: 8, speed: 7.0, gravity_pct: 90, wind_pct: 60, range: 20)` |
| 36 | `vortex_core` | `Modifier` | 4 | yes | `behaviours: [Vortex(radius: 88, strength: 96)]` |
| 37 | `shed_echo` | `Modifier` | 4 | yes | `behaviours: [ShedEcho]` |

### Sim & Content Changes
- **`crates/sim/src/tables.rs`, `crates/content/src/{schema,compile}.rs`:**
  - Added `DeliveryKind::Transmute` (requires `Material([...])` param in `compile.rs`), `TriggerKind::OnBounce`, and `Behaviour::{PhaseStep { distance }, Boomerang, ShedEcho, Vortex { radius, strength }}`.
- **`crates/sim/src/sim/spell.rs`:**
  - **`Transmute`:** one bounded integer disc pass (radius from `stats.range`, default 20, `CraterPct`-scaled and capped at 32 px) converts non-indestructible (`hardness < 255`) `Solid | Powder | Liquid` cells (never `Air`, no material names in `sim`, avoids solidifying non-solid cells inside living Artificers for INV-6) into the bound material via `Sim::put`, waking every modified 3×3 neighbourhood so converted powders/liquids immediately flow and react.
  - **`OnBounce` (all 5 locked rules):**
    1. Fires payload on each of the body's first 3 bounces (`ON_BOUNCE_MAX = 3` per-body counter, bounding free `BouncyShroom`/`Crystal` bounces).
    2. If the body never bounced (`bounce_triggers == 0`), fires once on final impact/expiry/mine detonation; if it already fired, final impact only detonates.
    3. Payload leaves along `outward(free, in_v)` (surface normal at `TRIGGER_POWER`).
    4. On `Drill`, `Arc`, and `Brush`, behaves as `on_impact`.
    5. Every copy fires (no extra `Copies` cap; bounded by `MAX_BODIES = 256`).
  - **`Vortex`:** `Sim::apply_vortexes` runs once per tick from a single id-ordered snapshot of live Vortex carriers, Artificers, and `Mode::Fly` bodies (integer-only `i64` math, zero `HashMap`, bounded by `MAX_SPEED`, cells not pulled in v1). Naturally lingers when paired with `timed_fuse` / `short_fuse`.
  - **`PhaseStep`:** pure `Sim::phase_step_origin` scans up to `distance` (48 px, stacked cap 128 px) along aim, stops at the first indestructible cell or map edge, and spawns at the farthest free cell before that. All copies fan from the shifted point; shared identically by `Sim::launch` and `Sim::preview`.
  - **`Boomerang`:** constant integer acceleration (`BOOMERANG_ACCEL = 64` Fx/tick²) back along the body's stored launch direction `(b.dx, b.dy)` inside `Sim::advance` (never orbits, matches `Sim::preview_shot` tick-for-tick).
  - **`ShedEcho`:** every 15 ticks, only the middle copy (`k == lead_copy(node)`) drops a reduced echo straight down (`vx = 0, vy > 0`), capped at 3 per body (`SHED_ECHO_MAX = 3`). Echoes carry `trigger: None`, `shed_echo: false`, `vortex_*: 0`, `boomerang: false`.
  - **Low-gravity sky-exit cull:** bodies rising (`vy <= 0`) past `SKY_CULL_Y = -128` with non-positive net vertical acceleration or `gravity_pct <= 25` (`float_rune`, `rail_lens`, upward-reversing `Boomerang`) return `Step::Gone` cleanly; normal high-arc lobs still return to the map.
  - **2-prong even-copy preview (`crates/sim/src/view.rs`, `crates/sim/src/sim/spell.rs`):** added `#[serde(default)] pub extra_paths: Vec<Vec<Px>>` on `ShotPreview`; even-copy fans (e.g. `twin_fork`) trace their companion prong into `extra_paths[0]` using the shared `trace_preview_copy` helper.
- **`crates/agent/src/obs.rs` (Lead-approved 1-line edit):** added `TriggerKind::OnBounce => "on bounce".into(),` so `cargo check -p agent` stays green.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

- `cargo fmt --check -p sim -p content -p agent`: **pass** (exit 0).
- `cargo clippy -j 2 -p sim -p content --all-targets -- -D warnings`: **pass** (exit 0, 0 warnings).
- `cargo nextest run -j 2 -p sim -p content`: **pass** (exit 0; includes all `sim` + `content` tests, `sb4_tier1` [7/7], `sb5_noita_runes` [11/11], and `sb1_random_books` 10,000-book flood stress covering all 38 modules).
- `cargo test -j 2 -p content --test sb5_noita_runes -- --nocapture`: **11 passed, 0 failed** (9.15 s):
  - `SB-5 Noita-combo flood stress: books=2000, casts=14000, peak_bodies=40/256` (0 panics, 0 overflows, 0 invariant violations).
- `cargo check -j 2 -p proto -p net -p agent -p harness`: **pass** (exit 0, 0 warnings; also checks `ui`).
- **INV-2 native vs `wasm32-wasip1` (`wasmtime`)** (`inv2_noita_combo_match_hash_trail`, exercising `Transmute`, `OnBounce`, `Vortex`, `PhaseStep`, `Boomerang`, `ShedEcho`, `starburst_ring`, and `twin_fork` + INV-3 snapshot round-trip): **10/10 trail samples + final hash bit-identical**:
  - `tick=30`: `fdb9ce8e539805aa`
  - `tick=60`: `120abedcaa2677fc`
  - `tick=90`: `3151842c0210326a`
  - `tick=120`: `8e14d287287fb03a`
  - `tick=150`: `d0a56123061cbe9c`
  - `tick=180`: `d8c289eba1ba2e07`
  - `tick=210`: `04de3df2a9bea2da`
  - `tick=240`: `a0c29f2ec4178b4b`
  - `tick=270`: `97e9720a58f0ba9a`
  - `tick=300` / `final`: `dbcff9a9a5f2ec07`

## Notes for PM / Follow-on Tracks

- **PM merge:** Bump `SIM_VERSION` once when merging `SB-5` alongside/after `Lives-1`, then re-record `tests/replays/*.json` and refresh `content/frozen_ids.ron` with indices `26..=37`.
- **Client (`juice.rs`):** `ShotPreview::extra_paths` now carries the companion prong for even-copy fans (`twin_fork`), ready for the aim-arc renderer to draw both prongs without further sim changes.
- **Agent (`obs.rs`):** Contains the Lead-approved 1-line `TriggerKind::OnBounce => "on bounce".into(),` arm; richer observation copy for `Transmute` and the new modifiers can land alongside `SB-5` UI/copy polish.
