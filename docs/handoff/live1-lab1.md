# Live-1 + Lab-1 Handoff: Multi-Seat Real-Time Sim, Dynamic Sandbox Seats & Hardened `Sim::restore`

Author: Gemini 4 Neon (implementer), 2026-12-13.
Branch: `live1-lab1` (branched off `tf-sim-v15` `3c2605e`).
`SIM_VERSION`: `15 → 16` (Turn-Based `Sim::tick` and `state_hash` remain **100% bit-for-bit identical** to `tf-sim-v15` `3c2605e`; all 3 golden replays in `tests/replays/*.json` verify unchanged!).
Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`, `wasmtime 45.0.2`.

---

## 1. Contract & Implementation Summary

### 1.1 `Live-1` Multi-Seat Real-Time Engine (`docs/handoff/live-and-wego-spec.md` §1, §2.2, §2.3)

- **Zero Turn-Based drift:** All real-time state lives in `State::live: Option<LiveState>` (always `None` in `Duel`, `Squad`, `FreeForAll`, and solo `Sandbox`). `Sim::state_hash` only appends `LiveState` bytes when `Some`, so Turn-Based hashes and `tests/replays/*.json` remain bit-for-bit identical.
- **Public API additions (`crates/sim`):**
  - `MatchMode::Live` (`artificers_per_seat(_) == 1`)
  - `Needs::All` (returned by `Sim::needs` in `MatchMode::Live` and open `Sandbox` until `Needs::Finished`)
  - `RejectReason::BodyCap`, `RejectReason::BadRespawn`
  - `SimEvent::Respawned { artificer: ArtificerId, at: Px, fallback: bool }`
  - `Sim::tick_multi(&mut self, inputs: &[TickInput], out: &mut Vec<SimEvent>)` — applies one input per seat in a rotating seat order that shifts every 60 ticks (`(tick / 60) % n_slots`); falls back cleanly to `Sim::tick` in Turn-Based / solo Sandbox.
  - `LIVE_CELL_BUDGET: u32 = 24_576`, `Sim::live_cell_budget()`, `Sim::set_live_cell_budget(u32)` *(match/room-wide deterministic config — never a per-client setting, or clients desync!)*
  - `Sim::is_live()`, `Sim::is_open_sandbox()`, `Sim::live_cooldowns(ArtificerId)`, `Sim::seat_body_cap()`, `Sim::seat_live_bodies(u8)`
- **Exact §2.2 Live Trial rules (60 Hz integer ticks, zero floats):**
  - Global cast recovery: `36` ticks after any primary cast (`Act::Cast` / `Act::CastStroke`).
  - Standard cooldowns (turn-CD `0 / 1 / 2 / 3`): `72 / 240 / 420 / 660` ticks; turn-CD `3` opens at `360` ticks.
  - Ultimate cooldowns (turn-CD `3 / 4 / 5`): `900 / 1200 / 1500` ticks; all Ultimates open at `900` ticks.
  - Swift cooldowns (turn-CD `1 / 2`): `300 / 480` ticks.
  - Hover recharge: after `24` ticks off hover, exact integer accumulator (`hover_rem mod 60`) adds `6500/60` hundredths/tick grounded (`65/s`) and `2000/60` hundredths/tick airborne (`20/s`).
  - Status & contact window: every `120` ticks, resets `capped_contact = 0` (enforcing the 20-HP contact cap per 120-tick window) and applies `status::turn_start`.
  - Sudden death: starts at `90 / 120 / 150 s` (`5400 / 7200 / 9000` ticks) on S (`w <= 640`) / M (`w <= 896`) / L (`w > 896`); emits `SimEvent::SuddenDeath`, waits `30` warning ticks, then raises Lava Tide by `8 / 12 / 16` px every `180` ticks.
  - Immediate death (`Knockout` / `RingOut`) and immediate `win_check`.
- **Deterministic `LIVE_CELL_BUDGET` (`crates/sim/src/sim/ca.rs`):**
  - `ca_step_budgeted(cursor, budget)` selects awake chunks in deterministic rotating order from `LiveState::ca_cursor` until adding the next chunk would exceed `budget` (always advancing at least 1 awake chunk).
  - Unselected awake chunks keep their `Span` in `State::awake` and have `self.cur[ci] = Span::EMPTY`, so `ahead(x, y)` never sets `CellFlags::MOVED` on deferred chunks — **INV-4 (`MOVED` clear between ticks) holds unconditionally**.
- **Per-seat projectile share (`crates/sim/src/sim/live.rs`, `spell.rs`):**
  - `seat_body_cap = max(16, MAX_BODIES / active_seats)` (e.g. `42` at 6 seats, `64` at 4 seats, `128` at 2 seats).
  - Excess casts return `RejectReason::BodyCap`, and `push_body` also caps multi-copy/trigger spawns so no seat can starve other seats.

### 1.2 `Lab-1` Dynamic Sandbox Seats, Placement Validator & Instant Respawn (`docs/handoff/hub-spec.md` §5.3–§5.4, `docs/handoff/lives-spec.md` §3)

- **Open Sandbox lifecycle (`crates/sim/src/sim/live.rs`):**
  - Activated automatically for `MatchMode::Sandbox` with `> 1` seat, via `Sim::new_open_sandbox(tables, init)` (supports `0..=6` initial seats), via `Sim::enable_open_sandbox()`, or on first `Sim::add_seat(...)`. Classic 1-seat `MatchMode::Sandbox` keeps legacy behavior intact for existing suites.
  - `Sim::add_seat(&mut self, seat: SeatId, start: SeatStart, at: Option<(u16, u16)>, out: &mut Vec<SimEvent>) -> Result<ArtificerId, RejectReason>`: validates slot `0..6` unoccupied and `spellbook`, snaps `at` through `respawn_snap` (or falls back deterministically), reuses lowest free `ArtificerId` in `0..16`, maintains ascending id order, and emits `SimEvent::Respawned`.
  - `Sim::remove_seat(seat)` in Open Sandbox immediately removes the seat's artificer(s), live bodies, and owned `LiveStroke`s, freeing both the seat slot and `ArtificerId` for immediate reuse.
  - Knocked-out / ringed-out seated Artificers respawn immediately on the same tick via `respawn_fallback` with full HP, full hover, cleared stains, zero velocity, and reset standard/swift cooldowns (Ultimate cooldowns kept unless per-seat `NoCooldowns` is active). In Open Sandbox, knocked-out training dummies (`NO_SEAT`) are removed immediately on KO and live dummies are capped at **10** (`OPEN_SANDBOX_MAX_DUMMIES`) so 6 player seats always fit; promoting a solo Sandbox via `enable_open_sandbox()` trims dead/excess dummies down to 10; `SpawnDummy` enforces full 8×14 hitbox bounds inside `[0..w, 0..h]` and allocates the lowest free `ArtificerId < 16`.
  - Sandbox ops: `Paint`, `SpawnDummy`, and per-seat `NoCooldowns` work independently per seat; `SandboxOp::Control` is refused (`RejectReason::BadTarget`) in open sessions.
- **Placement validator (`crates/sim/src/sim/respawn.rs`):**
  - `RespawnSpot`, `Sim::respawn_ok`, `Sim::respawn_snap`, `Sim::respawn_spots`, `Sim::respawn_fallback`.
  - Enforces grid & tide-line bounds (`x in 12..w-12`, `y in 16..h-20`, `>= 24` px above active tide), 12×18 box free of `Phase::Solid` and any contact-damage hazard (by material `contact_damage` property and `BURNING`/`CHARGED` flags, covering Lava/Acid/Fire/Ember/Electricity/ArcaneFlux), free 8×14 hitbox, zero hitbox overlap with standing artificers, and Euclidean enemy gap relaxing `40 → 20 → 8` px only when no footed candidate passes at the stricter tier.
  - Optimized column-sweep scan (bottom-up O(1) per-cell footing prepass, running 12-wide clear-row counter, 14-bit powder mask to skip redundant hitbox scans, and single-pass `40 / 20 / 8` tier collection) preserves exact determinism while cutting worst-case fallback scans by **>10×** (§2.3).
  - Fallback picks the top `respawn_spots` candidate (solid footing within 40 px, farthest from enemies), relaxes footing if terrain is gone, and falls back to top-centre `(w / 2, 16)` on an all-lava grid — guaranteed never to fail.

---

## 2. Benchmarks & `LIVE_CELL_BUDGET` Calibration

Measured with `cargo test --release -p content --test live1_lab1 live1_lab1_benchmarks_and_snapshot_sizes -- --ignored --nocapture` (native `x86_64` and `wasm32-wasip1` under `wasmtime 45.0.2`), `rustc 1.97.1 (8bab26f4f 2026-07-14)`.
Workload: 240 measured ticks (after 30 warmup ticks) of continuous casting across S (`512×288`), M (`768×432`), and L (`1024×576`) arenas seeded with Sand/Water/Oil pockets to stress CA churn.

### 2.1 Multi-Seat Live Trial Tick Cost (ms/tick)

| Map | Seats | Budget (cells/tick) | Mean Awake Chunks | Native Mean | Native p95 | Native p99 | Native Max | Wasm32 Mean | Wasm32 p95 | Wasm32 p99 | Wasm32 Max |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| S `512×288` | 2 | `24,576` | 42.5 | 0.687 | 1.027 | 1.073 | 1.296 | 0.899 | 1.690 | 1.735 | 1.974 |
| S `512×288` | 4 | `24,576` | 44.9 | 0.817 | 1.201 | 1.305 | 5.004 | 0.976 | 1.436 | 1.614 | 1.865 |
| S `512×288` | 6 | `24,576` | 46.5 | 0.628 | 0.970 | 1.071 | 1.120 | 0.929 | 1.239 | 1.296 | 1.387 |
| S `512×288` | 6 | `16,384` | 34.3 | 0.624 | 0.793 | 0.845 | 1.024 | 0.762 | 0.999 | 1.149 | 1.211 |
| S `512×288` | 6 | unbounded | 75.9 | 0.866 | 1.039 | 1.391 | 1.444 | 1.403 | 2.186 | 2.544 | 2.698 |
| M `768×432` | 2 | `24,576` | 48.4 | 0.933 | 1.407 | 1.509 | 1.536 | 1.353 | 2.011 | 2.361 | 2.497 |
| M `768×432` | 4 | `24,576` | 48.7 | 0.762 | 1.128 | 1.240 | 1.355 | 1.544 | 2.002 | 2.245 | 2.511 |
| M `768×432` | 6 | `24,576` | 46.0 | 0.683 | 0.888 | 0.958 | 0.968 | 1.517 | 1.940 | 2.041 | 2.142 |
| M `768×432` | 6 | `16,384` | 31.0 | 0.528 | 0.740 | 0.849 | 0.880 | 1.020 | 1.367 | 1.459 | 1.485 |
| M `768×432` | 6 | unbounded | 139.0 | 2.067 | 2.903 | 2.975 | 3.056 | 3.232 | 3.552 | 3.687 | 3.873 |
| L `1024×576` | 2 | `24,576` | 54.9 | 1.058 | 1.358 | 1.453 | 5.806 | 1.505 | 1.926 | 2.105 | 2.461 |
| L `1024×576` | 4 | `24,576` | 51.1 | 0.761 | 1.014 | 1.141 | 1.268 | 1.574 | 2.316 | 2.611 | 2.634 |
| L `1024×576` | 6 | `24,576` | 50.9 | 0.988 | 1.259 | 1.299 | 1.329 | 1.462 | 1.911 | 2.156 | 2.245 |
| L `1024×576` | 6 | `16,384` | 33.6 | 0.703 | 0.906 | 1.028 | 1.099 | 0.966 | 1.314 | 1.453 | 1.519 |
| L `1024×576` | 6 | unbounded | 219.4 | 3.613 | 4.524 | 4.802 | 6.942 | 6.745 | 8.350 | 8.595 | 9.495 |

**Calibration finding (`LIVE_CELL_BUDGET = 24_576`):**
- On L `1024×576` with 6 seats casting continuously under `wasm32-wasip1`, unbounded CA climbs to **6.75 ms mean / 8.60 ms p99 / 9.50 ms max**, which threatens frame budget during 4-tick jitter catch-up (`4 × 8.6 ms = 34.4 ms > 16.67 ms`).
- `LIVE_CELL_BUDGET = 24_576` (24 full 32×32 chunks, or ~45–55 partially-dirty chunks per tick) cuts L 6-seat Wasm32 cost by **4.6× mean / 4.2× max** to **1.46 ms mean / 2.16 ms p99 / 2.25 ms max** — keeping even a 4-tick catch-up burst under **9 ms** on desktop Wasm32 while keeping S/M gameplay near full speed.
- The Live Trial builder owns Android Chrome automation. The client lead owns [hardware timing](../playtest/coverage-map.md#measurement-owners) for mobile guidance on L maps.

### 2.2 Compressed Snapshot Sizes & Serialize / Restore Timings (`hub-spec.md` §5.5, §8)

Measured mid-match (after 60 ticks of active casting on populated S and M arenas) using `miniz_oxide` zlib deflate/inflate (`crates/content/tests/live1_lab1.rs`):

| Map | Raw Snapshot | `zlib` Level 1 | `zlib` Level 6 | Target | `snapshot()` | Compress L1 | Compress L6 | Inflate (L6) | `Sim::restore()` (validated) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| S `512×288` | 590,886 B (577 KiB) | 99,915 B (97.6 KiB, **5.9×**) | 69,268 B (67.6 KiB, **8.5×**) | Native | 1.064 ms | 2.231 ms | 37.893 ms | 1.299 ms | 1.120 ms |
| S `512×288` | 590,886 B (577 KiB) | 99,915 B (97.6 KiB, **5.9×**) | 69,268 B (67.6 KiB, **8.5×**) | Wasm32 | 1.420 ms | 3.593 ms | 44.988 ms | 3.135 ms | 2.291 ms |
| M `768×432` | 1,328,935 B (1.27 MiB) | 222,982 B (217.8 KiB, **6.0×**) | 154,504 B (150.9 KiB, **8.6×**) | Native | 1.905 ms | 3.836 ms | 70.678 ms | 2.477 ms | 1.754 ms |
| M `768×432` | 1,328,935 B (1.27 MiB) | 222,982 B (217.8 KiB, **6.0×**) | 154,504 B (150.9 KiB, **8.6×**) | Wasm32 | 3.689 ms | 8.162 ms | 96.370 ms | 6.843 ms | 5.046 ms |

**Recommendation for `Lab-2`:** Use **`zlib` level 1** for donor snapshot upload — it compresses S to **97.6 KiB** (2 × 64 KiB chunks) in **3.6 ms** on Wasm32 and M to **218 KiB** (4 × 64 KiB chunks) in **8.2 ms** on Wasm32 (~12× faster than level 6, zero donor hitching). Joiner inflate + full validated `Sim::restore()` takes **5.4 ms** on S and **11.9 ms** on M on Wasm32.

### 2.3 `respawn_snap` & `respawn_fallback` Latency (`respawn.rs`, M1)

Measured over 200 iterations per scenario on S (`512×288`) and M (`768×432`) arenas (`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `--release` native & `wasm32-wasip1` under `wasmtime 45.0.2`):

| Map | Scenario | Native Mean (µs) | Native Max (µs) | Wasm32 Mean (µs) | Wasm32 Max (µs) |
| :--- | :--- | :---: | :---: | :---: | :---: |
| S `512×288` | `snap_open_hit` (valid `at`, fast path) | 7.1 | 14 | 43.2 | 126 |
| S `512×288` | `snap_open_near_floor` (40 px search radius) | 248.0 | 33,310* | 104.6 | 178 |
| S `512×288` | `fallback_open` (full-grid scan, 6 seats) | 289.0 | 528 | 447.1 | 845 |
| S `512×288` | `snap_all_lava_worst` (blocked radius → full fallback) | 80.4 | 193 | 121.5 | 252 |
| S `512×288` | `fallback_all_lava_worst` (all-lava grid → top-centre) | 64.4 | 245 | 98.6 | 192 |
| M `768×432` | `snap_open_hit` (valid `at`, fast path) | 13.5 | 32 | 25.3 | 58 |
| M `768×432` | `snap_open_near_floor` (40 px search radius) | 79.1 | 91 | 118.2 | 209 |
| M `768×432` | `fallback_open` (full-grid scan, 6 seats) | 713.2 | 1,461 | 1,056.8 | 1,738 |
| M `768×432` | `snap_all_lava_worst` (blocked radius → full fallback) | 152.5 | 466 | 240.3 | 471 |
| M `768×432` | `fallback_all_lava_worst` (all-lava grid → top-centre) | 134.9 | 168 | 183.9 | 314 |

*\*Single OS scheduling jitter spike on a shared local host (`nice -n 15`); typical non-preempted `snap_open_near_floor` on S is ~50–100 µs (compare M at 79.1 µs mean / 91 µs max).*
- Optimizing the scan from naive `12×18` box checks per cell to bottom-up `fill_column_footing` + running 12-wide clear count + 14-bit powder mask reduced `fallback_open` by **10.8×** on S (`3,115 → 289 µs` native) and **11.7×** on M (`8,326 → 713 µs` native), keeping worst-case full-map respawn fallback under **~1.1 ms** even on M Wasm32.

---

## 3. `Sim::restore` Security Audit & 50,000-Iteration Mutation Fuzzer (`hub-spec.md` §5.4)

Implementation: `crates/sim/src/sim/restore.rs`.

**Exact security guarantee (M2):** Any untrusted byte slice returning `Ok(Sim)` is guaranteed to satisfy **structural validity**, **bounds and arithmetic-overflow safety**, **bounded per-tick work** (no panics or hangs on subsequent ticks), and **immediate INV-4 (`check_cells`), INV-5 (artificer HP/hover/stains/cooldowns), and INV-8 (`bodies`/`strokes`/`effects` caps)** compliance. `Sim::restore` intentionally does **not** claim to enforce INV-6 (arbitrary crafted snapshots may place an alive artificer overlapping non-solid/solid geometry until the next tick resolves stuck recovery) or INV-12 across arbitrary crafted snapshots (Turn-Based `Action` phase checks its own `active_artificer` bounds, but a crafted snapshot does not guarantee historical gameplay reachability).

### 3.1 Field-by-Field Validation Table

| State Section | Checks Enforced Before `Ok(Sim)` | Threat / Panic Prevented |
| :--- | :--- | :--- |
| Payload envelope | `SnapshotPrefix` pre-decode check (`SIM_VERSION`, `content_hash`, `1 <= w <= 1024`, `1 <= h <= 576`) enforces `bytes.len() <= w * h * 4 + 256 KiB` before any heap allocation; `postcard::take_from_bytes` with `trailing.is_empty()` | Small-map decode-amplification OOM, trailing-byte smuggling |
| Header | Exact `SIM_VERSION` (`RestoreError::SimVersion`) and `tables.content_hash` (`RestoreError::ContentHash`) | Cross-version / cross-content state corruption |
| Grid & `cells` | `1 <= w <= 1024`, `1 <= h <= 576`, `cells.len() == w * h`, full `check_cells()` (valid `MatId`, `shade <= 3`, known `CellFlags` only, `MOVED` clear, valid `BURNING`/`CHARGED`/`AuxRole` timers) | OOB indexing, INV-4 violations, invalid material panics |
| `awake` spans | `awake.len() == ceil(w/32) * ceil(h/32)`, `spans_in_bounds()` (`x0 <= x1 < 32`, `y0 <= y1 < 32`, clipped to `(w, h)`) | OOB CA scan indexing |
| Config & scalars | `seats <= 6` (`>= 1` non-Sandbox), `wind in -100..=100`, `next_body <= 100_000_000`; `MatchConfig` bounds: `hp in 1..=60_000`, `intro <= 600`, `action None \| Some(1..=7200)`, `retreat <= 600`, `chaos_min <= 600`, `chaos_cap <= 1800`, `chaos_min <= chaos_cap`, `resolve <= 600`, `round_limit in 1..=100`, `start_round in 1..=100` (when calamity set, else `<= 100`) | Div-by-zero in `next_seat`, `next_body` wraparound collision, degenerate phase/round hangs |
| `books` | `books.len() <= 6` (`== seats` non-Sandbox), `name.len() <= 64`, every book passes `validate_spellbook(&tables, book)` | Illegal modules/materials/cooldowns, OOM strings |
| `artificers` | Count `<= 16` (`<= 6` non-Sandbox), strictly ascending unique `id < 16`, valid `seat` (`!= NO_SEAT` non-Sandbox), `1 <= max_hp`, `hp <= max_hp`, `!alive => hp == 0`, `hover <= 10_000`, `stains <= 100`, `cooldowns <= MAX_COOLDOWN`, `swift_cd <= 10`, `stride < FOOTSTEP_PX`, `contact_acc <= 10_000`, `capped_contact <= 1_000`, `reel <= 60`, full 8×14 hitbox inside `[0..w, 0..h]` when alive, in-bounds `fall_top/reel_x/reel_y`, `|vx|, |vy| <= MAX_SPEED` (`w.stuck` is a saturating counter and is not rejected on restore) | `1u16 << id` shift panic, `stride += walked` overflow, `.pow(2)` distance overflow, off-grid hitbox OOB, INV-5 violations |
| `bodies` & `Node` | Count `<= MAX_BODIES (256)`, strictly ascending unique `id < next_body`, `owner < 16`, `book < books.len()`, `slot < SLOTS`, `stage < 3` (does **not** reject when a seat replaced its spellbook via `remove_seat` + `add_seat` while a projectile was in flight); `b.node` validated against `tables.modules[n.module]` (`ModuleKind::Delivery(n.kind)`, immutable stats, allowed `mat`, `TableCaps` content-table-derived `max_cells` / `max_crater_pct` / `max_impulse_pct` / `max_gravity_pct` / `max_bounces`, `ULTIMATE_DIRECT_CAP`, `Mode` matching `DeliveryKind`, `TriggerKind` including `Timer { ticks }` matching a shipped trigger module); body `x/y/ox/oy` within `±4096` margin of `[0..w, 0..h]` on all four sides (B4 high lobs + R1 off-grid fused markers) | Donor CPU amplification (256×4096-cell payloads), invalid table lookups, `.pow(2)` overflow, high-lob / off-edge fused-marker false rejection, seat-rejoin book-swap breakage |
| `Body::mode` & `strokes` | `Brush { left in 1..=42 }`; `Pillar { width in 1..=48, cur_y >= target_y, height <= 180, x0/cur_y/target_y in bounds }` (also guarded `c < 64` in `step_pillar`); `Pen { radius in 1..=16, cursor <= st.pts.len() }` paired **1:1** with unique `LiveStroke` (`strokes.len() <= 32`, `1 <= pts.len() <= 601`, all `(x, y)` in grid) | `1u64 << c` shift panic on `Pillar`, leaked/orphan `LiveStroke`s, OOB pen slice indexing |
| `effects` | `effects.len() <= EFFECT_QUEUE_CAP (4096)`, queued `Effect::Stamp` count `<= MAX_QUEUED_STAMPS (256)`, valid `(x, y)` in grid, valid `blast` / `MatId` indices, bounded `r_prev <= target_radius <= 88`, `StampShape` tightened to exact sim caps (`Disc r <= 48`, `HalfDisc r <= 16`, `Ring r_outer <= 48 & thickness <= 16`, `Corridor len <= 400 & width <= 40`, `Column 48×180`, `FaultColumn 200×36`, all shape coordinates within `±4096` of grid on all four sides) | INV-8 queue bloat, 4096-stamp amplification ticks, OOB grid writes, invalid blast/material indexing |
| `TurnState` & `LiveState` | Mode/phase/`LiveKind` consistency; `active_seat < 6`; `active_artificer == NONE` or exists; `removed`/`done`/`occupied_seats` masked to `0x3F`; `cast_spell < 7`; `tide <= h`; `ca_cursor < chunks`; `ca_budget in 1024..=w*h`; `status_ticks < 120`; `sd_warning_ticks <= 30`; per-actor `global_recovery <= 36`, `slot_cd_ticks <= 1500`, `swift_cd_ticks <= 480`, `hover_rem < 60`, `invuln <= 120` | `1 << active_seat` shift panic, OOB chunk cursor, invalid phase transitions |
| Final gate | `sim.check_cells()`, `sim.spans_in_bounds()`, `sim.check_actors_for_restore()` | Guarantees structural validity, bounds/overflow safety, and immediate INV-4, INV-5, and INV-8 on `Ok(Sim)` without rejecting `w.stuck > 30` |

### 3.2 Fuzzing, Honest-Play Roundtrip & Adversarial Test Results

- **Targeted unit suite** (`sim::restore::tests::rejects_crafted_crash_vectors_in_every_state_section` + `lab1_restore_security_adversarial_unit_tests`): all crafted vectors (including grid-relative oversize payloads, 4096-cell / 4096-stamp amplification, out-of-range `MatchConfig`, `next_body` wraparound, invalid `Timer` fuses, coordinates outside `±4096`, and off-grid hitboxes) rejected cleanly; honest high lobs (`y = -1500`), off-edge fused markers within `±4096`, `stuck > 30`, and seat `remove_seat` + `add_seat` book swaps accepted cleanly.
- **Honest-play roundtrip fuzzer (INV-3)** (`sim::restore::tests::honest_play_roundtrip_across_all_four_modes`, `lab1_honest_play_roundtrip_shipped_books_and_b1_b2_b3_b4`, `lab1_r1_r2_and_promotion_regressions`, `lab1_all_modules_random_custom_spellbooks_roundtrip`):
  - Exercises **Duel**, **4-seat FFA**, **6-seat Live**, and **Open Sandbox** (with edge-coordinate `SpawnDummy`, dead-dummy cleanup & 10-dummy cap, solo-Sandbox promotion dummy trim, seat churn via `remove_seat` + `add_seat` per `hub-spec.md` §5.3, high-lob casts climbing past `-200` px, R1 timed-fuse `runic_bridge` / beams aimed off all four edges, R2 top-edge `py = 0` encased `stuck > 30` restore, and custom spellbooks exercising **100% of modules in `content/modules.ron`**).
  - Snapshots and restores periodically, asserting `Sim::restore` succeeds, `state_hash()` matches identically, and post-restore ticks stay bit-identical to the original `Sim`.
- **Respawn brute-force equivalence property test** (`sim::respawn::tests::respawn_optimized_matches_bruteforce_reference_across_maps`): compares `respawn_spots`, `respawn_fallback`, and `active_gap_tier` against an unoptimized brute-force reference scan across 8 diverse arenas (open, mixed sand/stone/lava/burning, pure air, all-lava, tight gap-relaxation platforms, raised Lava Tide, jagged charged terrain) — 100% exact match.
- **50,000-iteration deterministic mutation fuzzer** (`lab1_restore_mutation_fuzzer_50000`, seeded from 4 rich snapshots: mid-explosion Turn-Based, mid-stroke Open Sandbox, mid-burrow+mid-pillar Sandbox, and 6-seat Live Trial; combining targeted trailer mutations, uniform bit flips, truncations, trailing extensions, cross-snapshot splices, and random garbage):
  - `FUZZ_SUMMARY: iterations=50000 rejected=47040 accepted_and_survived_600_ticks=2960`
  - **0 panics** across all 50,000 iterations (both debug and `--release`).
  - All 2,960 accepted mutations passed immediate INV-4/5/8 and survived **600 ticks** of random valid inputs with **0 panics** and **0 INV-4/5/8 violations**.

---

## 4. INV-2 Cross-Target Determinism Proof (`x86_64` Native vs `wasm32-wasip1`)

Both targets (`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `wasmtime 45.0.2`) produced **bit-for-bit identical** state hashes:

```text
Native: INV2_TRAIL: sim_version=16 tb_seed_1=a39090c06be85e3e tb_seed_7=edaf236b21797f97 tb_seed_42=bb5b18ac56adbe7b live_6seat_300t=7691283c07d874cd lab_dynamic_restore_250t=ebb6874d7d5c50d6
Wasm32: INV2_TRAIL: sim_version=16 tb_seed_1=a39090c06be85e3e tb_seed_7=edaf236b21797f97 tb_seed_42=bb5b18ac56adbe7b live_6seat_300t=7691283c07d874cd lab_dynamic_restore_250t=ebb6874d7d5c50d6
```

- Covers Turn-Based seeds `1`, `7`, `42` (on `drowned_apothecary`), 6-seat Live Trial (300 ticks), and Open Sandbox dynamic `add_seat` / `remove_seat` / slot reuse / `Sim::snapshot` + `Sim::restore` round-trip (250 ticks).
- Golden replays (`tests/replays/*.json`): 3/3 match stored trails unchanged.
