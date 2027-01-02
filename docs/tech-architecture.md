# Technical Architecture Specification

**Game title** — **Artificers**
**Owner:** Technical Designer (Fable)
**Companion docs:** [`creative-design.md`](creative-design.md) ("CD §…"), [`ui-and-audio-spec.md`](ui-and-audio-spec.md) ("UA §…"), both by Neon; [`deploy-conventions.md`](deploy-conventions.md) (Concierge).
**Status:** v1.1. Adds UI architecture and UI-walking QA (§10), art and audio hooks (§11), the Fly deploy conventions (§4.5) and a parallel build plan (§7). No source code exists yet; code blocks here are specifications, not files.
**Versions checked 2026-12-10:** Bevy 0.20.1 (MSRV 1.97.1, edition 2024, `webgl2` still a default platform feature); nixpkgs `nixos-26.05` ships rustc 1.95.0, trunk 0.21.14, wasm-bindgen-cli 0.2.121, binaryen 129, flyctl 0.4.52.

---

## 0. Decisions at a glance

| # | Decision | Reversible? |
| :-: | :--- | :--- |
| D1 | **Deterministic lockstep.** Every peer runs the same integer-only simulation; only inputs travel. No host-authoritative state streaming. | **One-way door** (§2.1) |
| D2 | The simulation is a **plain Rust library (`sim`)**, not Bevy ECS. Bevy is a view over it. | One-way in practice |
| D3 | **Turn-leader pacing:** the active seat is the only input source, so it simulates with zero latency and everyone else trails by network delay. No rollback, no input delay. | Follows from D1 + turn-based design |
| D4 | **The relay never simulates.** It is a sequencer: it orders messages, keeps the input log, compares client hashes and enforces deadlines. The same sequencer code runs in a browser tab as the P2P host. | Cheap to revisit |
| D5 | World = static solids + cellular automaton + axis-aligned bodies. **No rotating pixel rigid bodies.** | Costly to revisit (§2.5) |
| D6 | All turn phases are measured in **sim ticks at 60 Hz**, identical in browser and headless. Headless just runs unthrottled. | Easy |
| D7 | Web build is **WebGL2, single-threaded WASM**. CPU cellular automaton, GPU only draws. | Easy to add WebGPU later |
| D8 | Rooms are **in-memory soft state**; there is no database, account system or UGC gallery in v1. UGC travels as files, links and relayed blobs. | Additive later |
| D9 | P2P fallback is **WebRTC data channels, star topology, copy-paste signaling**, so it needs no server of ours. | Additive later |
| D10 | Data tunes numbers and composition; **new verbs need code.** Materials, reactions, modules and statuses are tables over a closed set of Rust behaviours. | Easy |
| D11 | **UI is a pure model plus a Bevy view.** Screens, modals, forms and validation live in a Bevy-free `ui` crate that emits a semantic node tree; `bevy_ui` only draws it. The same tree is the UI-walking QA surface, headless and in the browser (§10). | Costly to retrofit, so decided now |

The operator has asked to stay out of the loop until there is a playable prototype, so every decision here is **provisional and in force**. §9 lists the ones to revisit at the first playtest.

---

## 1. Workspace and crate layout

```
artificers/
├─ flake.nix  flake.lock  rust-toolchain.toml  Cargo.toml  .cargo/config.toml  Trunk.toml
├─ crates/
│  ├─ sim/        deterministic core: grid, CA, bodies, wizards, spells, turn machine, snapshot, hash
│  ├─ content/    data schemas, RON loading, validation, compile to sim tables; UGC codecs (PNG, share codes)
│  ├─ proto/      wire messages, codec, replay format, RoomCore (sequencer), Lockstep (log → sim driver)
│  ├─ net/        Transport trait + WebSocket (native, wasm), WebRTC (wasm), Loopback implementations
│  ├─ agent/      Observation builder, Action schema, controllers (macro action → tick inputs), aim preview, bots
│  ├─ audio/      Bevy-free audio director: events, stats, UI cues → backend commands (§11.2)
│  ├─ ui/         Bevy-free UI model: screens, modals, forms, validation, UiSnapshot, QA id registry (§10)
│  ├─ harness/    lib + `artificers-cli` CLI: match runner, batch, replay verify/bisect, stdio JSON-RPC, LLM seat, invariants, UI walker
│  ├─ relay/      Fly binary: HTTP + WebSocket + RoomCore + static files + room routing
│  └─ client/     Bevy app (wasm; native window for dev): render, input, UI view, audio, storage, JS bridges
├─ content/       materials.ron element-families.ron vapor-forms.json statuses.ron modules.ron calamities.ron render.ron theme.ron audio.ron spellbooks/ levels/
├─ web/           index.html and static shell for trunk
├─ deploy/        fly.toml, Dockerfile, deploy script
└─ tests/         golden replays, CA scenario fixtures, UI suites
```

Dependency layers, lowest first. A crate may depend only on crates in lower layers, and only on those listed in the table:

```
layer 0   sim
layer 1   content        proto (sim's input and hash types only)
layer 2   agent          net            audio
layer 3   ui             relay
layer 4   harness        client
```

| Crate | May depend on | Must not depend on |
| :--- | :--- | :--- |
| `sim` | `serde`, `postcard`, `xxhash-rust`, `bitflags` | Bevy, `std::time`, `rand`, threads, any float maths, `HashMap` |
| `content` | `sim`, `serde`, `postcard` (canonical UGC forms, §3.6), `ron`, `serde_json` (level and skin metadata chunks), `png`, `miniz_oxide`, `base64`, `xxhash-rust` (the profile container checksum, `profiles-spec` §2.1; the same crate `sim` uses, so there is one XXH3 implementation) | Bevy, I/O beyond bytes in/out |
| `proto` | `sim` (types), `serde`, `postcard`, `xxhash-rust` (the `ARRP` replay file checksum, `replays-and-inspect-spec` §4; the same crate `sim` and `content` use); for the party layer (`hub-spec` §4, from `Party-1`): `blake3` with default features off plus `std` (the party code is derived from the party secret) and `subtle` (constant-time comparison of tokens and secrets) | sockets, async runtimes, Bevy |
| `net` | `proto`; native: `tokio`, `tokio-tungstenite`; behind the optional `wss` feature (TLS for native clients such as `artificers-cli join`): `rustls` with the `aws-lc-rs` provider chosen explicitly, `webpki-roots`; wasm: `web-sys`, `wasm-bindgen`, `js-sys` | Bevy, `sim`, OpenSSL |
| `agent` | `sim`, `content`, `serde`, `serde_json` | Bevy, sockets |
| `audio` | `sim` (event and stats types), `content` (synth patch definitions, `native-spec` §3.2), `serde`, `ron` (its `audio.ron` section) | Bevy, `web-sys`, clocks, randomness, feeding back into the sim |
| `ui` | `sim`, `content`, `proto` (lobby types), `agent`, `serde` | Bevy, sockets, storage, clocks |
| `harness` | `sim`, `content`, `proto`, `agent`, `ui`, `audio`, `serde_json` (UI suite files, JSON-RPC); `net` behind the `online` feature; `tokio`, `reqwest` behind the `llm` feature | Bevy |
| `relay` | `proto`, `net` without `wss`, `tokio`, `axum`. Private feedback only uses `serde`, `serde_json`, `reqwest`, `rustls`, `webpki-roots` and `aws-lc-rs` for outbound storage writes. | `sim` logic, `content`, Bevy, inbound TLS |
| `client` | everything except `harness`, `relay`; `bevy` with a minimal 2D feature set; `serde_json` (`window.__artificers_ui` bridge JSON, §5.6); wasm: `wgpu-types` at exactly the version Bevy uses, for one type Bevy does not pass on (a picture the page decoded, `hub/picture.rs`) | — |

Why this shape:

- **Only `client` touches Bevy.** Bevy ships a breaking release roughly every four months (0.18 Jan 2026, 0.19 Jun, 0.20 Oct). Migrations stay confined to one crate, and the headless harness and relay build in seconds.
- **`agent` is separate from `harness`** because the browser client embeds it too: offline bot opponents, and a JS bridge that lets browser-driving QA agents use the same observation/action surface (§5.6).
- **`RoomCore` lives in `proto`, not `relay`,** because the P2P host runs it in the browser (§4.6), and local play runs it over `Loopback` so there is one code path for local, relay and P2P matches.
- **`ui` is separate from `client`** so every screen and modal can be walked in CI with no GPU and no browser (§10).
- Crate names carry no game name, so retitling (CD §8) costs one binary name and one Fly app name.

Workspace lints: `unsafe_code = "forbid"` in `sim`, `content`, `proto`, `agent`, `relay`. `sim` additionally denies `clippy::float_arithmetic`, and bans `std::collections::HashMap`/`HashSet`, `std::time`, and `rand` via `clippy::disallowed_types`/`disallowed_methods`.

---

## 2. Simulation and physics engine

### 2.1 Determinism versus host authority (D1)

| Requirement | Deterministic lockstep (chosen) | Host-authoritative state streaming |
| :--- | :--- | :--- |
| Cheap, scale-to-zero relay | Relay forwards under 1 KB/s per room and holds a log of a few hundred KB. Thousands of rooms per shared vCPU. | Either the relay simulates (CPU billed per room-second, state lost on stop) or a client hosts and the relay still carries a state stream. |
| Falling-sand bandwidth | Inputs only. An explosion that rewrites 20 000 cells costs zero bytes. | Cell deltas for a reactive world are the worst case for delta compression. |
| P2P fallback | Same protocol, any peer can sequence; nobody is trusted more than anyone else because everyone verifies hashes. | The host owns the truth, sees inputs first and ends the match if they leave. |
| LLM QA | A match is `(build, content, level, loadouts, seed, input log)`. Any bug is replayable bit for bit; batch results are reproducible. | Replays need recorded state; bugs depend on timing. |
| Cheating surface | No hidden information exists in this game. Invalid inputs are rejected identically by every peer. Residual risks are aim assistance and stalling (handled by the sequencer, §4.3). | Host can cheat freely in P2P. |
| Cost | Sim must be bit-identical on x86-64, aarch64 and wasm32: no floats, fixed iteration orders, versioned content. Peers on different builds cannot play together. | None of that discipline. |

The cost is real but one-time and enforceable by lints and CI (§5.5). The benefits recur on every axis the operator asked for, so lockstep is the recommendation. It is a one-way door: retrofitting determinism into a float-based sim is a rewrite.

### 2.2 Determinism rules (binding on every line of `sim`)

1. **No floating point.** Positions and velocities are `Fx = i32` with 8 fractional bits (1 px = 256 units). Angles are `u16` binary angles (65 536 per turn). `sin`/`cos` come from a committed 1024-entry quarter-wave table (Q14); distances use integer `isqrt`.
2. **Explicit integer widths.** No `usize` in arithmetic that reaches state, hashes or serialisation (wasm32 is 32-bit). `overflow-checks = true` for `sim` in every profile so all targets agree on overflow; use `wrapping_*`/`saturating_*` where overflow is intended.
3. **Stateless randomness.** `rng(seed, tick, x, y, stream) -> u32` is a counter-based integer hash. There is no RNG state to advance, so results do not depend on evaluation order.
4. **Fixed iteration order.** Cells row-major within the scan rule of §2.4; bodies and wizards in ascending ID; effects first-in first-out. No hash-map iteration; sorts are stable or have total keys.
5. **Bounded work.** Every flood fill, explosion and spawn has a per-tick budget. Work over budget stays queued and continues next tick. The caps are part of the rules, not a performance hint.
6. **No ambient inputs.** No wall clock, OS randomness, threads, locale or environment.
7. **The sim never panics on input.** Illegal inputs are ignored and reported as events.
8. **Canonical serialisation.** Snapshots are `postcard` with a fixed field order; `restore(snapshot(s))` hashes identically to `s`.
9. **Versioning.** `SIM_VERSION` is bumped on any behaviour change. `sim_id = hash(SIM_VERSION, content_hash)` gates rooms and replays. A release that changes `sim_id`, by its content alone too, also raises `PROTO_VERSION`, the only number by which the relay itself refuses an old page (`crates/harness/tests/versions.rs`).

### 2.3 State model

```rust
pub struct Sim {            // plain data, `Clone`; a clone is a snapshot
    tick: u32, seed: u64,
    grid: Grid,             // cells + chunk metadata
    bodies: Vec<Body>,      // projectiles, mines, props; stable ascending BodyId
    wizards: Vec<Wizard>,
    effects: VecDeque<Effect>,
    turn: TurnState,        // phase machine, order, wind, round, sudden death
    tables: Arc<Tables>,    // compiled content; not in snapshots, identified by content_hash
}
impl Sim {
    pub fn new(tables: Arc<Tables>, init: &MatchInit) -> Result<Sim, InitError>;
    pub fn needs(&self) -> Needs;                    // Input(SeatId) | Nothing | Finished(Outcome)
    pub fn tick(&mut self, input: TickInput, out: &mut Vec<SimEvent>);   // exactly one tick
    pub fn stats(&self) -> &TickStats;               // continuous activity of the last tick, §2.6
    pub fn drain_render_dirty(&mut self, out: &mut Vec<DirtyRect>);  // cell rects changed since the last drain, §2.8
    pub fn preview_shot(&self, wizard: WizardId, wand: u8, aim: Angle, power: u8,
                        max_ticks: u16, out: &mut ShotPreview) -> Result<(), RejectReason>;  // §5.3
    pub fn state_hash(&mut self) -> u64;             // incremental, see §2.7
    pub fn snapshot(&self) -> Vec<u8>;
    pub fn restore(tables: Arc<Tables>, bytes: &[u8]) -> Result<Sim, RestoreError>;
}
```

**Coordinates everywhere** (sim, files, wire, LLM interface): `x` right, `y` down, row 0 at the top. **Angles everywhere:** 0° points right, 90° points up.

**Cell: 4 bytes, array-of-structs, one flat row-major array.**

| Byte | Field | Use |
| :-: | :--- | :--- |
| 0 | `mat` | Material ID. CD uses 0–27; tables are sized for up to 64. |
| 1 | `aux` | Per-material counter chosen by the material's `aux` role: remaining lifetime (gas, fire, ember), corrosion budget (acid), or unused. |
| 2 | `flags` | `MOVED` (transient within a tick, §2.4), `BURNING`, `CHARGED`, `DECAL` (§3.6), four spare. |
| 3 | `shade` | Colour variant assigned at creation; travels with the cell so moving sand does not shimmer. |

The renderer packs the visible fields into an `Rg8Uint` texture (§2.8). The simulator keeps all four bytes.

**Chunks are metadata, not storage.** The grid is covered by 32×32 chunks (16×9 for 512×288; edge chunks are clipped for sizes that are not multiples of 32). Each chunk holds: current and next dirty rectangle, a render-dirty rectangle, a cached hash and a hash-dirty bit. Supported sizes: 512×288 canonical, 640×360 large, hard cap 1024×576.

**Fire and electricity** are each two things: a transient cell material in air (`Fire`, `Electricity`) and a flag on a cell that keeps its material (`BURNING` wood stays wood until it burns out; `CHARGED` metal stays metal). Behaviour matches CD §2; this is representation only.

- **Stand-ins:** `Tables.flags` names the material each flag stands in for (`burning_as`, `charged_as`). A reaction lookup for a cell pair tries, first hit wins: (stand-in a, stand-in b), (stand-in a, b), (a, stand-in b), (a, b). When a rule matches through a stand-in, a "becomes" on that side clears the flag and keeps the material, so water douses burning wood instead of deleting it.
- **Burning:** a material that can burn has a `burn` block (duration range, what it becomes, flame and smoke chances). The burn timer is the cell's `aux`.
- **Charge:** a `Conduct` effect sets `CHARGED` for `charge_ticks`; that timer is also the cell's `aux`.
- **One `aux`, one owner.** Because both timers use `aux`, a material with a `burn` block or the `Conductive` tag must have no other `aux` role, and no material may have both. `content` rejects violations at compile time.

### 2.4 Cellular automaton

- **Phases:** `Solid` (never moves), `Powder`, `Liquid`, `Gas`, `Energy`. Movement is by phase with per-material parameters (density, flow distance, wind response).
- **Scan:** only chunks with a non-empty dirty rectangle, rows bottom to top, x direction alternating by tick parity. A cell written this tick into a position the scan has not reached yet gets the `MOVED` flag, and the scan clears the flag on arrival instead of updating the cell again; this covers rising gases in a bottom-up scan. **`MOVED` is clear on every cell between ticks** (INV-4): a write into a position the scan will not reach this tick (a sleeping chunk, outside the dirty rectangle) must not set it.
- **Movement:** powders fall, then slide diagonally; liquids fall, then spread up to `flow` cells; gases rise and drift. Denser displaces lighter by swapping. Wind biases the direction choice for materials with `wind > 0`.
- **Reactions:** each updated cell samples one random 4-neighbour and looks up a dense `N×N` pair table. Entries carry a probability (`u16` threshold), result materials or flag changes, optional spawned by-products, optional aux consumption and an optional `Effect`.
- **Unwoken cells:** a dirty rectangle also covers cells that nothing woke. The scan leaves them out: nothing beside them changed, so their update would do nothing (`Sim::ca_scan` has the argument). Since SIM 42 the woken cells, one bit each, are the state that is hashed and written to snapshots; the rectangle is only the box round them. The Live Trial's cell budget counts woken cells. Debug builds run every visit left out and panic if it did something, except in a restored sim: a snapshot can hold anything, but all who restore it still agree. **Every write that can give a neighbour something to do must wake it.**
- **Keep-awake rule:** a cell re-marks itself dirty if any 4-neighbour pair has a table entry, or if it has a running lifetime, decay, burn or charge timer. Without this, a low-probability reaction (acid on stone) freezes the first time its roll fails and the chunk sleeps.
- **Bounds** (Neon's ruling after the first QA round: only the bottom edge is lethal). Cells leaving the left, right or bottom edge are deleted; the top edge is a ceiling for cells. Wizards are clamped at the left, right and top edges, which act as walls and a ceiling for them, so hovering never carries a wizard out of the arena; they are rung out only by falling through the bottom (the abyss). Projectiles and other bodies despawn when they leave by the left, right or bottom edge, and may arc above the top and return.

### 2.5 Solids, loose matter and bodies (D5)

| Layer | Contents | Motion |
| :--- | :--- | :--- |
| Static solids | `Solid`-phase cells | None. Unsupported terrain floats (the *Worms* rule) in Phase 1. |
| Loose matter | Powder, liquid, gas, energy cells | CA, §2.4 |
| Bodies | Wizards, projectiles, flasks, mines, props (tombstone) | Fixed-point position and velocity, axis-aligned box or small pixel mask, swept against the grid one pixel at a time. Speed cap 12 px/tick, so sweeps are bounded and nothing tunnels. |

- Bodies collide with the grid, not with each other, except hit tests between projectiles and wizard hitboxes (8×14, CD §1.2).
- Bodies do not displace cells. A wizard wading through water gets drag and a stain; the water does not part.
- A prop that comes to rest **stamps** its mask into the grid as solid cells and stops being a body.
- **Collapse (Phase 2, per-material `collapses` flag):** after destruction, a budgeted flood fill finds solid components no longer connected to an anchor (`Bedrock` or the level edge). Their cells convert to the material's `rubble` powder (`Wood → Ember/Ash`, `Dirt → Sand`). This delivers "the bridge falls" without a rigid-body solver.
- **Rejected: Noita-style rotating pixel rigid bodies.** A deterministic fixed-point rigid solver with pixel re-rasterisation is the single most expensive feature we could add, and CD's mechanics do not require it.

### 2.6 Tick pipeline (fixed order)

1. **Input:** apply this tick's `TickInput` for the active seat if the phase is interactive.
2. **Wizards:** movement intents, auto-step, hover, casting (spawns bodies or effects).
3. **Bodies:** integrate, collide, fire triggers, enqueue effects.
4. **Effects:** drain the queue up to budget: `Explode`, `SpawnCells`, `Conduct` (flood through conductive cells, radius and cell caps), `FlashFill` (connected gas cloud), `Warp`, `Polymorph`, `Impulse`.
5. **CA step** over awake chunks; reactions may enqueue effects for the next tick. While somebody aims only falling and flowing go on (CD §2.4); the rest waits awake.
6. **Wizard–world contact:** stains, contact damage, status timers, ring-out.
7. **Turn machine:** timers, quiescence test, transitions, sudden-death director, win check. Emits `SimEvent`s.

`SimEvent` is the single output stream of discrete happenings for everything outside the sim: particles, audio one-shots, camera, damage banners, the LLM event log and QA anomaly detectors. Continuous activity is reported as **`TickStats`**: per-tick counters by audio class (cells burning, corrosion reactions, quenches, and so on) with an x-centroid for panning. A reaction row opts in with an `sfx` class; the automaton increments a counter instead of emitting hundreds of events (UA §2.1). Events and stats are not state and are never hashed.

### 2.7 State hash and snapshots

- Hash = `xxh3_64` over (chunk hashes in row-major order, then serialised bodies, wizards, effects, turn state, tick). Only hash-dirty chunks are recomputed.
- Every client computes it at each `TURN_RESOLVE` entry (and every tick under `--paranoid` in the harness).
- Every client keeps one **turn-start snapshot** (a `Clone`, under 1 MB). It is the recovery primitive for forfeits (§4.3), resync, editor "Reset Blueprint", aim preview and replay seeking.
- In a live room (§4.3) every client computes the hash every 120 ticks instead, and a joiner may start from another player's `Sim::snapshot` bytes. **`Sim::restore` treats those bytes as hostile:** it validates every field, and a restored sim passes INV-4, INV-5 and INV-8 or the restore fails (`hub-spec` §5.4). It never panics, and a sim that restores must run on arbitrary input without panicking; a mutation fuzzer holds both. Compressed donor snapshots stay under `1 MiB` (`1,048,576` B): in six-seat busy worlds (`content::snapshot::delivery_samples::sample_busy_worlds`), medium open sessions peaked at `458,671` B on SIM 42 / `463,453` B on SIM 43, and large Live Trials peaked at `638,817` B on SIM 42 / `653,909` B on SIM 43 ([measurement](perf/2026-12-27-snapshot-size.md)).

### 2.8 Rendering pipeline (Bevy 0.20, WebGL2)

The Bevy app holds the sim in a resource. One system in `Update` decides how many ticks to run this frame (0 when starved for input, 1 normally, up to 8 when catching up, capped at a 10 ms slice), then mirrors sim state into view entities. `FixedUpdate` is not used: pacing is driven by the input log, not by Bevy's clock.

| Stage | What happens |
| :--- | :--- |
| Upload | Extract groups dirty 32×32 chunks into rectangles. Each `Rg8Uint` texel carries the material in R and the burning and charged flags plus two shade bits in G. The renderer packs each rectangle into a reusable buffer for `RenderQueue::write_texture` (`texSubImage2D` on WebGL2). Neighbours share a write at up to 16 KiB extra. A whole board costs 288 KiB at 512×288 and 1,152 KiB at 1024×576. |
| World pass | One quad with a custom 2D material. The fragment shader does `textureLoad` on the cell texture, looks up a small material LUT texture (colour by `mat` × `shade`, plus per-material render parameters), samples four neighbours for the edge highlight and inner shadow that CD §4.1 calls the polish layer, and animates liquids, `BURNING` and `CHARGED` from a time uniform. |
| Light pass | Emissive cells, projectiles and wand tips are written to a quarter-resolution target (128×72), blurred separably and added back with flicker (UA §1.3). The prototype ships the simple version; the world pass must render correctly with it switched off (`toggle.settings.bloom`). |
| Sprites | Wizards, projectiles and props are ordinary nearest-filtered sprites mirrored from sim bodies. Wizard skins are composited on the CPU into a small atlas at match load, with the team rim outline baked in. |
| Screen blit | The world pass and the sprites render into an offscreen target at cell resolution (one pixel per cell), and a screen camera draws that target scaled by a whole number of screen pixels per cell with nearest sampling. This keeps every cell and sprite pixel-aligned at any zoom, costs one fragment per cell instead of one per screen pixel, and gives the light pass its input at the right resolution. Camera follow, pan and zoom move the blit, not the world. |
| Cosmetics | Particles, damage numbers, screen shake, hitstop, audio: all client-only, driven by `SimEvent`. Hitstop freezes presentation for at most three frames; the sim keeps ticking. |
| UI | `bevy_ui` in-canvas, drawing the node tree produced by the `ui` crate (§10). Works identically native and web. |

Constraints that come with WebGL2: no compute shaders and no storage textures, hence the CPU automaton; plain WGSL/WESL that naga can lower to GLSL ES 3.0; integer textures are read with `textureLoad` only.

**Confirmed by the C1 render spike:** sub-rectangle upload through `RenderQueue::write_texture` works on WebGL2 with Bevy 0.20, and the world shader reads the integer texture with `textureLoad`. **Keep `Msaa::Off` on the world camera:** 4× MSAA tripled frame time on software GL, and nearest-sampled pixel art gains nothing from it. The spike measured on software GL and the developer's GPU; the client lead owns an [automated reference-laptop run](playtest/coverage-map.md#measurement-owners) against the 60 fps target in §2.9.

### 2.9 Performance budgets

Reference machine: 2020-class four-core laptop, Chrome, 512×288.

| Budget | Target | Hard limit |
| :--- | :--- | :--- |
| Sim tick, typical (under 20 % of chunks awake) | ≤ 1.5 ms | — |
| Sim tick, worst case (all chunks awake) | ≤ 4 ms | 6 ms |
| Texture upload + extraction | ≤ 1 ms | 2 ms |
| Bevy render + UI | ≤ 6 ms | 8 ms |
| Frame total | 60 fps with 4 ms headroom | — |
| Catch-up rate in browser | ≥ 8× real time | — |
| Native headless | ≥ 20× real time per core, typical | ≥ 5× worst case |
| WASM download (brotli) | ≤ 5 MB | 8 MB |
| WASM heap | ≤ 256 MB | — |
| Active-seat uplink / per-client downlink | ≤ 1 KB/s | 4 KB/s |
| Bodies alive | — | 256 |
| Explosions resolved per tick | — | 16 (rest queue) |
| Cells visited per flood-fill effect | — | 4096 |

The 640×360 arena has 56 % more cells; it ships only if the worst-case tick stays under the hard limit (CD §1.2 already makes it conditional). Escape hatch if budgets fail: run `sim` in a Web Worker and transfer the cell buffer, which the crate split already permits.

---

## 3. Data-driven schemas

Authoring format is RON under `content/`. The `content` crate parses it, validates it and compiles it to integer `Tables` (the type is defined in `sim`, which consumes it, and re-exported by `content`); `content_hash` is the hash of the compiled tables. Decimal literals (probabilities, multipliers) are converted to fixed-point once at load, never inside the sim. Native builds hot-reload content in the sandbox.

### 3.1 Materials

```ron
Material(
  id: 17, name: "Acid", glyph: "a",              // glyph is shared by test fixtures and the LLM map
  phase: Liquid, density: 120, flow: 4, wind: 0,
  hardness: 0,                                   // blast resistance; 255 = indestructible
  tags: [Corrosive, Hazard],
  aux: Budget(4),                                // None | Lifetime(min, max, on_expire) | Decay(p, on_expire) | Budget(n)
  surface: None,                                 // solids: Some((friction: 20, bounce: 0))
  stain: Some((kind: Corroding, rate: 12)),      // gauge points per contact tick
  contact_damage: Some((per_tick: 5, kind: Corrode)),        // health in each damage tick, see below
  rubble: None, collapses: false,
  render: (palette: ["#7CFC00", "#66E000", "#93FF2B", "#58C800"], emissive: 40, edge: Soft, anim: Bubble),
  obs: (priority: 8, hazard: Corrode),           // drives downsampling and hazard summaries (§5.2)
)
```

`contact_damage.per_tick` is what the material takes in one `sim::DAMAGE_TICK` (30 ticks), before statuses. Each wizard keeps what every damage kind has dealt in the current tick (`Artificer::dealt`, state); a hit lands only for what it is above that, so the strongest of a kind counts and the order of hits doesn't matter. In turn-based matches reactions, gas and this damage run on the turn's own clock (`TurnState::world`, `Sim::world_stands`). The rules are in CD §2.4.

### 3.2 Reactions

A reagent is a material or a tag; tag rules are expanded into the dense pair table at compile time, and a conflict between two rules for the same ordered pair is a content error.

```ron
Reaction(a: Mat(Acid),      b: Tag(Corrodible), p: 0.08, a_aux: -1, b_becomes: Air, spawn: [(Smoke, Above, 0.1)]),
Reaction(a: Mat(Acid),      b: Mat(Metal),      p: 0.20, a_aux: -1, b_becomes: ToxicGas),
Reaction(a: Mat(Lava),      b: Mat(Water),      p: 0.50, a_becomes: Stone, b_becomes: Steam),
Reaction(a: Tag(Flammable), b: Tag(Igniter),    p: 0.04, a_flag: Set(BURNING)),
Reaction(a: Mat(Gunpowder), b: Tag(Igniter),    p: 1.00, a_becomes: Air, effect: Explode("gunpowder_cell")),
```

Non-local outcomes are `Effect`s with named parameter blocks (`blasts.ron`: radius, power, damage, impulse, debris, and the halo fields `ignite_pct` and `halo_spawn: Some((mat, one_in))`, both defaulting to off). The effect set is closed (§2.6 step 4); adding one is a code change. Every reaction in CD §2.2 maps to a pair rule or one of these effects.

What an explosion does to cells (playtest iteration 1, chain reactions):

- Solids and powders inside the crater are destroyed as before. **Liquids inside the crater stay**; one with burn properties is set `BURNING` through the same helper reactions use, so its burn timer is initialised. Liquids are not scattered.
- An explosive cell inside the crater becomes `flags.burning_as`, and one in four of them also queues a secondary `Explode` with `flags.chain_blast` at full size, credited to the same seat as the parent. Every queued secondary consumes one explosive cell and no explosion creates one (`content` rejects a `debris` or `halo_spawn` material that is explosive), so a chain ends when the fuel does. The queue cap and the per-tick effect budget are unchanged; an effect dropped at the cap is dropped identically on every machine.
- The halo (`radius < d ≤ radius + 2`) is per blast, from data: `ignite_pct` sets `BURNING` on cells that have burn properties, and `halo_spawn` puts its material in one in `one_in` air cells. The sim names no material here.
- Each of these choices reads its own bits of the cell's random value, so retuning one never shifts another.

### 3.3 Statuses

Table of `{kind, gauge thresholds, duration in turns, modifiers}` where modifiers come from a closed list: move speed %, hover efficiency %, damage-taken % by kind, start-of-turn damage, breaks-on-damage threshold, immunity-after. Polymorph's hitbox and input restriction are code keyed off the status kind.

### 3.4 Spells and wands

```ron
Module(id: "lobbed_bomb", kind: Delivery(Lob), pts: 3,
       stats: (damage: 24, speed: 5.5, gravity_pct: 100, wind_pct: 100, blast: "bomb", bounces: 0)),
Module(id: "flask", kind: Delivery(Flask), pts: 2, param: Material([Water, Oil, Acid, Slime, ArcaneFlux, HexOoze, Gunpowder, Brimstone]),
       stats: (damage: 6, cells: 90)),
Module(id: "on_impact", kind: Trigger(OnImpact), pts: 2),
Module(id: "timed_fuse", kind: Trigger(Timer(ticks: 90)), pts: 1),
Module(id: "triple_cast", kind: Modifier, pts: 3,
       mods: [Copies(3), SpreadDeg(18), DamagePct(50), CellsPct(60)]),
Module(id: "knockback_surge", kind: Modifier, pts: 2, mods: [DamagePct(70), ImpulsePct(185)]),
```

- **Closed sets in code:** delivery kinds (`Bolt`, `Lob`, `Flask`, `Brush`, `Arc`, `Saw`, `Drill`, `Mine`), trigger kinds (`OnImpact`, `Timer`, `Apex`), behaviour modifiers (`Trail(Mat)`, `Cryo`, `Dig`, `Homing`), utilities. **Open in data:** every number, the stat modifiers (`Copies`, `SpreadDeg`, `DamagePct`, `ImpulsePct`, `GravityPct`, `CraterPct`, `Bounces`, `CellsPct`), allowed material parameters, costs.
- **SIM 19 spell order.** See creative design §3.1. The editor, validator and compiler share rune_targets. A delivery closes its modifiers. Only the first trigger between consecutive deliveries links them. Compile emits a node per delivery. A stage is a volley ending at the next active trigger, inclusive. Bodies retain their stage index, so the snapshot layout is unchanged. Five slots allow two active links and at most three stages. Fork expansion and preview use the same integer angles. Two five-ray fans plus a single delivery bound an opening volley to eleven rays. Existing work, stroke and body caps still apply.
- **Spellbook validation.** Seven equal shortcuts share 100 points under [the emitter rules](emitter-spellcraft.md). The two wire arrays (5 and 2) retain their encoding in PROTO 6. SIM 31 uses [one recovery curve](spell-cooldowns.md) for Turn-Based and Live Trial. The price includes extra emitters and rays and excludes both idle purchases and Cooldown levels when setting the base wait. All workshop shortcuts start ready. INV-12 checks all seven slots during Action. If needed the shortest remaining wait clears on turn end, with ties resolved left to right.
- **Runtime:** firing instantiates the root cast into 1–3 bodies, each carrying an index to its child cast. When the trigger fires, the child is instantiated at the body's position with a direction rule per trigger kind. Worst case 27 bodies per cast, inside the 256 cap.
- **Spellbook wire form:** `{name, wands: [[ModuleRef; 1..=5]; 4], swift: UtilityId}` with `ModuleRef = (module index, optional material)`. About 40 bytes in `postcard`, so a share code is about 55 base64url characters.

### 3.5 Turn and retreat-window state machine

| Phase | Ticks (default) | Interactive | Ends when |
| :--- | :-: | :-: | :--- |
| `TurnIntro` | 60 | no | timer. Entry applies wind shift, hover refill, status ticks. If the status tick knocks the wizard out, the turn is skipped in the same tick: no `TurnIntro`, no `TurnBegan`, `turn` does not advance, and the win check runs before the next seat is tried. |
| `Action` | 1200 (900 / 1200 / 1800 / unlimited) | **yes** | primary cast → `Retreat`; `EndTurn` or timer → `TurnResolve` |
| `Retreat` | 180 (120–300) | **yes** | timer |
| `Chaos` | 90 min, 480 cap | no | quiescent after the minimum, or cap |
| `TurnResolve` | 60 | no | timer. Entry computes the state hash; exit runs deaths, sudden death, win check, next seat. |

- **Quiescent** means: no live projectile bodies, empty effect queue, no armed-and-pending triggers, every living wizard grounded and below rest speed. Ambient CA activity does not count (CD §1.3 anti-stall rule).
- **Input for one interactive tick:**

```rust
pub struct TickInput { pub buttons: u8, pub aim: u16, pub act: Option<Act> }   // buttons: LEFT RIGHT HOVER DOWN CHARGE
pub enum Act { Cast { wand: u8, power: u8 }, Swift { power: u8 }, EndTurn }   // power 1..=100
```

  Charging is client UI; the sim sees only the release with its power. `aim` is read every tick, which is what makes the Material Brush steerable during `Retreat`.
- Non-interactive phases consume no input, so every peer free-runs them. This is what removes the need for a shared clock (§4.2).
- `MatchConfig` carries mode, teams, HP, the tick counts above, sudden-death mode and start round, gravity and wind presets. `Sandbox` mode replaces the machine with a single always-interactive phase and is local-only in v1.
- Sudden-death calamities are a closed enum with data parameters, run by the director at `TurnResolve`.

### 3.6 UGC formats

All codecs and validators live in `content`, pure and shared by client and CLI.

| Asset | Primary file form | Canonical form (hashed, sent on the wire) | Typical size |
| :--- | :--- | :--- | :--- |
| **Level** | Indexed 8-bit PNG, **palette index = material ID**, palette colours = material display colours. Metadata JSON in a private ancillary chunk `arLv`. Indices 240–255 reserved for markers. Share code: `arl1.<hex>`. | `LevelBlob` = `[LEVEL_FORMAT = 1] ++ postcard{meta, w, h, rle(mat ids)}`, deflated | 2–20 KB |
| **Prefab stamp** | Same PNG form, index 255 = "leave untouched" | same | < 1 KB |
| **Skin** | PNG sheet (`32×32`) with chunk `arSk`, or share code `ars2.<hex>` | `[SKIN_FORMAT = 2] ++ postcard{layers, custom: [[u8; 3]; 7], epitaph}` (hat 16×10, robe 12×12, Focus 10×4, tombstone 12×14; `0` transparent, `1..=24` frozen curated palette, `25..=31` custom RGB; 32-char epitaph; `profiles-spec.md` §1) | ~400 B |
| **Spellbook** | Share code `arb2.<hex>`, `arb3.<hex>` or `arb4.<hex>` | Formats 2 and 3 use the original unnamed shortcuts. Format 4 carries the seven optional spell titles and optional artwork. | 4 KiB limit |
| **Profile / Share bundle** | `.artificers` (magic `ARPF`, format `1`, `xxh3_64` checksum; `profiles-spec.md` §2) | `ARPF` container wrapping `postcard(ProfileBody)` (flags bit 0 = `BUNDLE`) | 20–100 KB (cap 4 MiB) |
| **Replay** | `.artreplay` (player file with magic `ARRP`, format `3` and `xxh3_64` checksum), share code `arrp1.` or a JSON harness fixture | `postcard{sim_id, MatchStart, referenced blobs, log entries, turn hashes}` (§4.4), wrapped in `ARRP` with advisory `ReplaySummary` for `.artreplay` | 50–300 KB (cap 4 MiB) |

- A level PNG opens in any image viewer and can be painted in any pixel editor that preserves palettes. Levels contain materials only; per-pixel custom colours are not supported (the polish shader and `shade` provide the look).
- Level metadata: `{format, title, author, theme, gravity_pct, wind_profile, sudden_death, spawns: [[x, y]]}`. Validation implements CD §4.2 exactly.
- Skins are cosmetic and never enter sim state, with one exception: the **tombstone's opacity mask** (21 bytes) is in `MatchInit` because it becomes terrain. Its colours are drawn by the client over cells carrying the `DECAL` flag and erode as those cells are destroyed.
- Share codes carry versioned bytes in lowercase hexadecimal. Decoders ignore whitespace and accept either hex case. An unnamed book keeps `arb2` or, if painted, `arb3`. An override selects `arb4`. Each spell title and book name is bounded to 20 Unicode scalars and must be safe to display on one line. Empty spell titles request the authored or generated name. Profile items store the same bytes. Skin and level codes remain `ars2` and `arl1`.
- A single-spell link carries only the selected recipe and optional title. The fragment `#spell=1.<recipe>` has no title. Version 2 puts the hex-encoded UTF-8 title before the recipe. Both are limited to 4,096 bytes. Comparisons and Undo keep the title and recipe together.
- Replay container version 1 uses the original seat layout, including in dynamic join records. The loader upgrades those records under the same allocation budget before structural checks. Version 2 retains titles for display. The replay link envelope still uses `arrp1.`. Only recordings with the current simulation identity can run.

---

## 4. Networking architecture

### 4.1 Layers

```
client / headless bot                              relay (Fly)  or  P2P host tab
┌──────────────────────────┐                      ┌────────────────────────────┐
│ Lockstep (proto)  ── drives sim from the log    │ RoomCore (proto): order, log, │
│ Session (net)     ── room protocol, reconnect   │ seats, hash quorum, deadlines │
│ Transport (net)   ── WebSocket | WebRTC | Loopback  ◄────►  Transport endpoints │
└──────────────────────────┘                      └────────────────────────────┘
```

```rust
pub trait Transport {                       // reliable, ordered, message-oriented; poll-based, no async in the API
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError>;
    fn poll(&mut self) -> Option<TransportEvent>;      // Open | Message(Vec<u8>) | Closed(Reason)
    fn close(&mut self);
}
```

Implementations: `WsNative` (tokio-tungstenite, for bots and tests), `WsWeb` (`web-sys` WebSocket), `RtcWeb` (`web-sys` `RTCPeerConnection`, one reliable ordered data channel), `Loopback` (in-process, for hot-seat, P2P host's own seat, and tests).

### 4.2 Lockstep with a turn leader

- The canonical match is an ordered **log**: `Start(MatchStart)` (§4.4), then `Input{seat, turn, frames}` and `Ctl` entries. The sequencer assigns order; everyone applies entries in that order.
- `Lockstep` loop: ask `sim.needs()`. If `Nothing`, tick. If `Input(seat)`, take the next frame from the log for that seat and turn, or wait. Frames from the wrong seat or a finished turn are discarded by every peer identically.
- The **active client** simulates its own inputs immediately and sends them in batches of four ticks (15 messages per second, run-length encoded, typically under 20 bytes each). Observers buffer two ticks and trail by network delay. Handoff slack is absorbed by `TurnResolve` + `TurnIntro` and by catch-up.
- Wall-clock time never enters the sim. A slow active machine slows that turn for everyone, bounded by the deadline below.

### 4.3 Sequencer rules (`RoomCore`, pure: `handle(now, from, msg) -> outputs`, `tick(now) -> outputs`)

- **Turn tracking without simulating:** at each `TurnResolve` every client sends `TurnHash{turn, tick, hash, next_seat}` (`next_seat` is `None` when the match is over). A strict majority of connected, seat-owning connections agreeing on a `TurnHash` advances the turn and names the next active seat. Turn 0's active seat is `sim::first_seat(seed, seats)`, one function used by the sequencer and the sim's turn machine, so the first mover is not always the room creator.
- **Desync:** any `TurnHash` that differs from another for the same turn is a desync and is always recorded, with a desync bundle (replay + hash trail) offered for `artificers-cli replay bisect`. If a strict majority agrees, the dissenting connections are sent `Desync` and their seats leave (`Ctl::SeatLeft`), including a dissenting hash that arrives after the turn advanced; the match continues for the majority. If no strict majority is possible (every 1v1 disagreement), the match ends as no-contest. Only local spectators may submit a check hash. Relay watchers cannot send hashes or count toward a quorum.
- **Deadline:** when turn *n* reaches quorum, turn *n+1* must reach quorum within the longest possible turn (a pass, or a cast at the last moment with a shot still flying) + think allowance + 5 s. Think allowance is 0 for human seats, a host setting for the admin's own bots (`RoomConfig.bot_think_ms`, default 45 s), and a lobby setting for `LLM Harness Slot` seats: `LobbyState.llm_think_s` (default 120), set by the admin with `LobbyOp::SetLlmThink` and clamped by the sequencer to 15 s..`RoomConfig.llm_think_max_s` (default 600). This is how an LLM can play online: its client simply produces ticks late. The allowance is wall-clock and lives only in the sequencer; it is not part of `MatchConfig`, `MatchStart` or `sim_id`, and a replay never needs it.
- **When a `Ctl` entry applies:** `Lockstep` reads the next log entry only when the sim needs input and has no buffered frames, so the tick at which every entry applies is a function of the log order alone, never of arrival time. A `Ctl` logged during a non-interactive phase therefore applies at the first interactive tick that follows.
- **Speculation:** the turn leader applies its own inputs before they are echoed. If the log delivers anything other than the echo of its next unconfirmed frames, it restores the snapshot taken where speculation began and replays the canonical log. It sends its `TurnHash` only once all its frames for the turn are confirmed. The leader can display a predicted final turn, but the result, scorecard and replay must wait for the room to confirm the input. A dropped connection during this interval still requires a reconnect.
- **`Ctl::Forfeit(seat)`** on a missed deadline: if the sim needs input from `seat` when the entry is read, that tick's input is `EndTurn`, the rest of the turn is fed default inputs, and later frames for the turn are dropped. Read at any other time (the turn already ended in log order) it does nothing.
- **Two graces.** A connection silent for `leave_grace_ms` (10 s) is closed and its seats become ownerless; a closed transport does the same at once. An ownerless seat is only logged as **`Ctl::SeatLeft(seat)`** after `RoomConfig.away_grace_ms` (120 s), so a phone that was locked or switched to another app can come back with its token. The match does not wait for it: if the *active* seat is ownerless and has been gone for `leave_grace_ms`, the sequencer logs `Ctl::Forfeit(seat)` for that turn, and a seat that is already away when its turn starts forfeits on the next room tick. A match therefore stalls at most 10 s per turn for an absent player; that player loses turns, then the seat. This is sequencer policy only: both entries already exist, so the wire, the log format and replays are unchanged. The client must match it: a relay `Session` gives up 130 s after losing its link (not 30 s, which a frozen tab has already spent when it wakes) and retries at once, with its backoff reset, when the page becomes visible. P2P is unchanged (§4.6): its links cannot reconnect.
- **The lobby waits for nobody.** Before a match starts, `LeaveSeat` frees a player's own seat at once; the client sends it when the player leaves for good. An ownerless seat is freed after `away_grace_ms`, once somebody else is waiting in the room; the seat of a guest who is not ready already after `unready_grace_ms` (30 s). The room remembers at most six freed seats: a returning token gets its seat back with its book and clothes, in the row where it was, for an open page knows its seat by the row; or `InProgress` if the match has started. A kicked token gets `BadToken`. When the host leaves for good, the first connected player becomes host and drives the built-in bots. Seats after a freed one move up, and down again when it comes back, so the room frees no seat for 2 s after somebody came in, whose page has to find its row first, and for 1.5 s it ignores a kick or a team change on a row that moved without that admin's doing and sends the lobby again; a book or skin sent for a player's old seat number goes to the seat they have now. In a running match `LeaveSeat` is refused and seats are kept as above. Wire and handoff formats are unchanged: an older server refuses the message and keeps the seat, and an older page that only closes its link is freed by the grace.
- **`Ctl::SeatLeft(seat)`**, when read: `Lockstep` calls `Sim::remove_seat` and nothing else; it is legal at any tick. The sim does the rest: the seat is never active again and its wizards are removed at the next `TurnResolve`. If the seat was active in an interactive phase, the sim stops needing input and ends that phase itself on the next tick (`Action → TurnResolve`, `Retreat → Chaos`). If the removal leaves at most one team, an `Action` phase ends the same way whoever's turn it is, so a concede in a duel shows the result at once instead of waiting for the opponent to finish their turn.
- **Reconnect and late join (turn-based rooms):** a client presents its seat token and the last sequence number it applied and receives the rest of the log. An admitted party watcher or a reloaded tab receives the whole log and fast-forwards. A turn-based room keeps its whole log; it has no snapshot join and no mid-match seat join.
- **Live rooms** (Live Trial and open sessions; contracts in `live-and-wego-spec` §2.1 and `hub-spec` §5). The sequencer owns a 60 Hz clock and closes a `Bundle` of every seat's input each 2 ticks, without waiting for anyone and without simulating. It keeps a **log ring of 10 800 ticks** (3 minutes), not the whole log, so joining works differently:
  - **Catch-up is paged.** A connection that is behind receives at most 64 log entries per pump, with headroom left in its socket queue, in strict sequence order. Until it is level it receives no live bundles, casts no hash vote and cannot take a seat.
  - **Join by log.** A reconnect whose `resume_seq` is still in the ring receives the tail. A fresh join receives the whole log when the room is under 1 800 ticks old and its start entry is still in the ring.
  - **Join by snapshot.** Otherwise the sequencer picks the next hash tick `T` and asks a donor for its state at `T`: the admin first, then a seated connection, then any other. A connection is never a donor while it is catching up, has its tab hidden, was ejected for a hash mismatch, or already failed as a donor in this epoch. The donor uploads at most 1 MiB compressed, in 60 KiB chunks, and the relay forwards the chunks without storing them. The joiner checks the blob hash, inflates with a bound, runs `Sim::restore` (§2.7), checks the tick, and checks the state hash against the agreed one when the room has it. It then receives the log from `T`, paged.
  - **Failover.** A donor has 3 s to begin after `T` is emitted and 15 s to finish. A joiner may reject a snapshot (3 times per connection) and is offered the next donor; a joiner that has rejected every donor is closed, and its rejects never affect other joiners or the room. Only when no caught-up, visible client exists does an open session restart its epoch (`OpenStart` again with the current seats), and never more than once per 10 s.
  - **State hash every 120 ticks.** Clients send `LiveHash{tick, hash, ended, outcome}`. A strict majority of seated, caught-up connections makes a hash the agreed one; dissenters are sent `Desync` and their seats leave. Only seated connections create votes; anyone else is only compared with the agreed hash. A vote counts only for a checkpoint newer than the newest agreed one and within **480 ticks (8 s)** of the sequencer's clock. This bounds the pending votes, so no minority can crowd out a checkpoint; a seated client further behind than that does not vote until it catches up, and nothing is ejected or restarted meanwhile. When no majority is possible, a Live Trial ends as no-contest and an open session restarts its epoch. A Live Trial ends when a majority reports `ended`.
  - **Seats.** In an open session `EnterSeat` and `LeaveSeat` are logged as `Ctl::SeatJoined` and `Ctl::SeatLeft` in the next bundle and apply before its first tick. A leave is never dropped; at most 6 joins fit one bundle. A closed connection leaves its seat at once, a tab hidden for 30 s leaves its seat, and a seat left ownerless by a drain handoff leaves after `away_grace_ms`. A Live Trial keeps the two graces above.
  - **Connections.** A live room holds at most 14 connections, and one per token: a `Hello` with a known token closes every older connection that holds it.
- **Seat ownership:** one connection may own several seats. `Welcome` tells a client its `ConnId`, and every `LobbySeat` names its `owner`. `LobbyOp::AddLocalSeat` adds another human seat owned by the same connection, which is how **hot-seat** play works, locally over `Loopback` and in online rooms. **Bot seats** are owned by the lobby admin's connection (`Easy Bot`, `Tactical Bot`) or reserved for an external `artificers-cli join` client (`LLM Harness Slot`, UA §3.4). `Input` names its seat, and the sequencer accepts it only from the owner.
- **Claiming an LLM slot:** `AddBot(LlmHarness)` mints the slot's seat token from host entropy and sends it to the admin's connection alone as `ClaimToken{seat, token}`; it is sent again to any connection that becomes admin and after a `Kick` renumbers seats. The admin shows it as 32 hex digits. A `Hello` carrying it takes the slot through the reconnect path, so the same token reconnects the seat mid-match; a `Hello` without it never gets the slot, and a wrong token is `BadToken`. The claimed slot readies itself with `SetReady`. Whoever holds the token can take the seat, and that includes the admin: this is accepted, since the admin can already kick the seat.
- **Wizards per seat** follow from the mode and the seat count through one function in `sim` (`MatchMode::wizards_per_seat`), used by the sequencer when it builds `MatchStart` and by the lobby UI.
- **Admin role:** the room creator administers the lobby (map, timers, kick, start); nothing else depends on it. In relay rooms it can pass to somebody else:
  - **In the lobby the host may be away.** A hidden page sends nothing and loses its connection after 10 s, a reload at once. The role, the seat and the bots wait for `away_grace_ms` (120 s), and nobody can start meanwhile. Coming back for less than 3 s, as a hidden page does now and then, doesn't start the time again. Then the first connected player becomes host and drives the bots, and the seat is freed.
  - **The maker gets it back.** Whenever the creator returns with their token before the match, they are host again. What the host in between changed stays. A press of theirs that comes within 1.5 s of it is answered with the lobby, not an error. Once the creator has left for good (`LeaveSeat`, or a kick), the next host has the same rights. Whoever leaves for good or is kicked with their last seat loses the freed ones too, so their token opens nothing.
  - **In a match it passes on at once,** for the bots need a driver, and it does not come back.
  - Nothing of it is on the wire: `LobbyState.admin` names a seat whose owner may be `None`. A handoff carries the creator and the admin; the waiting starts anew on the other Machine.
- **`Ctl::Concede(seat)`** is requested by a client with `ClientMsg::Concede(seat)` (the pause-menu forfeit) and is applied exactly like `SeatLeft`.
- **Tokens and entropy:** a connection gets one reconnect token covering every seat it owns; bot seats move to the new admin when the admin role migrates. `RoomCore` stays pure by taking fresh random bytes from its host as an argument (the relay's OS generator, the browser's `crypto.getRandomValues`). Tokens and match seeds are those bytes, not values derived from a room secret through a non-cryptographic hash.
- A room holds six seats. A running turn match or Live Trial also admits eight party watchers, independently of sixteen pending challenges. Watchers have no seat, token, admin rights or vote. They receive no ephemeral traffic and never keep a room alive. Only local rooms accept spectator Hello. Protocol 9 keeps client messages and input bundles within 4 KiB. The server can send up to 8 KiB for Welcome, LobbyState, Start and OpenStart. Blob and snapshot chunks retain their 64 KiB limit. Validate the direction and message kind before granting extra space. Apply per-connection rate limits and close on unknown tags.
- A book carries up to 148 entries across seven shortcuts, including the extra rows for terrain stamps. The UI and game use the shared point budget. Per-slot titles stay in room state and are excluded from physics. Restore them from the seat roster after a snapshot join. See the [maximum roster test and migration notes](playtest/known-issues.md#workshop-review-sim-34).

Live Trials share the existing ring with up to eight verified viewers, one cursor each.
The relay rounds closure times up to 50 ms buckets and holds their sequences for five
seconds. It serves player traffic first. A stalled viewer who loses the cursor leaves
without a donor request. A handoff ages imported history anew. The last bundles survive
the transition to Over until the delayed stream finishes or its viewers leave.
Only after the result and every bundle have aged, and the viewer's own cursor reaches
the end, a final LobbyState repeats the public setup from Welcome. No other LobbyState
goes to that viewer. A split match sends Desync instead. The viewer can finish a complete
trial locally, playing the final three seconds at normal speed.
See [sizes and replay timing](perf/2026-12-27-live-watch.md).

### 4.4 Wire protocol

Room protocol 12 accompanies SIM 47. The existing calamity choice selects the Storm.
Each peer derives strikes from the seed and the round or Live clock. A powder launch
adds a flight countdown to the Artificer snapshot. A queued explosion distinguishes a
powder payload from a shot that ignites loose powder. The new content hash and simulation
version require a fresh room handshake. The party protocol stays unchanged.

Room protocol 11 appends `live_rules` to the match config: the Live Trial mode, chosen by the
host. The last Live Trial hash also carries a tally of knockouts and stolen lives, exactly
beside an outcome. The tally is no part of the vote; the relay only counts it, without names.

Room protocol 10 appends `WalkDummies(bool)` to `SandboxOp`. It travels in the usual logged
seat inputs. Both the Practice switch and each dummy's facing are in the state hash and
snapshot. The separate party protocol stays at 3.

Protocol 10 also carries the winning team or draw on the last Live Trial hash. Reports
must have an outcome exactly when `ended` is true. A majority must agree on both
the hash and the outcome. The relay stores that result with the finished room. A player
still receiving history or a snapshot gets `MatchEnded` before the socket closes.
A returning player with a valid seat token gets the same answer while the room exists.
Delayed viewers still play through the delayed ending. A result without a complete
history shows the team number or a draw and omits the score sheet and replay.

Protocol 9 appends `WantWatchTicket`, `Watch` and `WatchProof` to the client messages, and
`WatchTicket`, `WatchChallenge` and `Watchers` to server messages. Welcome adds `log_end`,
the first sequence beyond the history at admission. For turns, each new Welcome holds both
human and bot input until that history has arrived and played. Live streams keep their own timing. A watcher starts with
`Watch` instead of `Hello`. The room sends the roster after Welcome and whenever it changes.
A bad proof yields only `CannotWatch`. Only Ping and the current proof are legal on a watching socket.
A fresh challenge is due after 60 s. The room measures the 120 s maximum from challenge issue so
holding an answer cannot prolong access. First proof, silence and result grace each last 10 s.
[Watching](handoff/watching-plan.md) specifies the proof bytes and timing.
Both handoff formats are version 2. Incompatible Machines refuse adoption. Existing SIM 42 games
can finish on the draining Machine during its 300 s termination window. Old clients must update.

One binary frame per message: `[tag: u8][postcard body]`. `Hello` carries `proto_version` and `sim_id`; a room accepts only one `sim_id`, and a mismatch tells the client to reload.

| Direction | Messages |
| :--- | :--- |
| Client → sequencer | `Hello{proto, sim_id, room, token, name, role, resume_seq}`, `Lobby(op)`, `Blob{hash, offset, bytes}`, `Input{seat, turn, frames}`, `TurnHash{..}`, `Concede(seat)`, `Ephemeral(bytes)`, `Ping` |
| Sequencer → client | `Welcome{conn, seat, token, lobby, log_from, log_end}`, `LobbyState`, `Blob{..}`, `Log{seq, entry}`, `Ephemeral{from, bytes}`, `Desync{turn}`, `Draining`, `Error{code}`, `Pong`, `ClaimToken{seat, token}` (admin only) |

- **Live rooms add** (§4.3): client → sequencer `LiveInput{seat, frames}`, `LiveHash{..}`, `EnterSeat{start, at}`, `LeaveSeat(seat)`, `SnapshotBegin{..}`, `SnapshotChunk{..}`, `SnapshotReject{transfer_id}`, `ResetEpoch`, `TabHidden(bool)`; sequencer → client `SnapshotWanted{transfer_id, tick}`, `SnapshotPending{..}`, `SnapshotBegin{..}`, `SnapshotChunk{..}`, `SnapshotAbort{transfer_id}`. Their log entries are `OpenStart{epoch, start}` and `Bundle{first_tick, ctl, inputs}`, and `Ctl` gains `SeatJoined{seat, start, at}`. Only the two `SnapshotChunk` frames may use the 64 KB cap, and the cap is checked per direction before decoding.
- Lobby: seats, ready flags, `MatchConfig`, each seat's spellbook and skin, the host's level. Blobs (level, skins) are content-addressed by `BlobHash` (`xxh3_128` of the canonical bytes) and capped. `BlobHash`, `MatchStart` and `SeatStart` are defined in `sim` and re-exported by `proto`, because `content::resolve` needs them and `content` may not depend on `proto`; the room checks the hash on upload and forwards blobs to joiners. Each client checks the level and reports `LobbyOp::LevelOk { level, spawns }` or `BlobBad`. A factory without a count can acknowledge the blob with `BlobOk`. The room uses the smallest reported capacity, rejects a start that fails `MatchMode::fits_map` with `MapTooSmall`, and clears the reports when the map changes. Reports survive handoff. Every peer validates the actual level at resolve time.
- **The sequencer never sees decoded content.** When all seats are ready and have acknowledged the level, it emits

  ```rust
  LogEntry::Start(MatchStart { seed, config: MatchConfig, level: BlobHash,
                               seats: Vec<SeatStart { team, wizards, spellbook, tombstone: TombstoneMask, skin: Option<BlobHash> }> })
  ```

  with a seed it draws. Even a full roster with maximal titles and stamps fits the 8 KiB server limit. The tombstone mask is supplied by the seat's owner with its skin (`LobbyOp::SetSkin { seat, skin, tombstone }`); the sequencer cannot derive it because it never decodes blobs. Any 12×14 mask is legal sim input, so a mask that disagrees with the skin art only makes that player's own tombstone look wrong.
- **Each peer resolves it:** `content::resolve(&MatchStart, &blobs, &tables) -> Result<sim::MatchInit, ResolveError>` decodes the level into cells and spawns, validates level rules and spellbook budgets, and replaces an invalid loadout with the default spellbook deterministically. `sim::MatchInit` (decoded cells, about 147 KB at 512×288) is the sim's input and never travels. Local matches, the harness and replays build a `MatchStart` plus blobs and go through the same function, so there is one start path.
- A resolve failure after `Start` can only mean a peer acknowledged a level it could not decode; that peer reports a desync and leaves.
- `Ephemeral` (emotes, chat, cursor) is fanned out but not logged and cannot affect the sim.

### 4.5 Fly.io relay

The private playtest inbox accepts one explicit, bounded JSON submission at
`POST /api/feedback`. The only outbound TLS exception in §1 is the HTTPS writer
to a dedicated private Tigris bucket. It receives a key limited to creating
feedback objects. The owner reads them separately. There is no public read route.
Fly still terminates incoming TLS. See [feedback](handoff/feedback.md).

One static Rust binary, **one Fly app** (relay and static client together), N identical Machines, region `sjc`, domain `<app>.fly.dev`. This section follows [`deploy-conventions.md`](deploy-conventions.md).

| Concern | Design |
| :--- | :--- |
| Endpoints | `GET /` and hashed assets (static client, brotli, immutable caching); `POST /api/rooms` (create on this Machine); `GET /ws?room=<code>` (WebSocket); `GET /healthz`. A second listener on the private network (`fly-local-6pn`) serves `GET /internal/owns?room=<code>` to sibling Machines only. |
| Room codes | Six characters, Crockford base32, random (UA §3.4: `?room=XXXXXX`). On create, the Machine asks its siblings whether the code exists and redraws on a hit. |
| Room affinity | Rooms live in one Machine's memory. A Machine that receives a WebSocket request for a code it does not own asks the running siblings (`<app>.internal` lists them) who does, caches the answer, and replies **without upgrading** with `fly-replay: instance=<machine id>`. If nobody owns it the client gets `err.join.not_found`. No shared store. |
| Horizontal scaling | `POST /api/rooms` lands wherever Fly Proxy balances it. Concurrency is `type = "connections"` with a soft limit, so the proxy starts another stopped Machine when running ones fill. A Machine that is draining or over its room cap answers creation with `fly-replay: elsewhere=true`. Capacity is added with `fly scale count`; the proxy starts Machines but never creates them. |
| Scale to zero | `RELAY_IDLE_EXIT_SECS = "300"`, `auto_stop_machines = "off"`, restart policy `on-failure`, `auto_start_machines = true`, `min_machines_running = 0`. **Open WebSockets don't keep a Machine up** (found live on 2026-12-22): with more than one awake, the proxy sets one aside every few minutes to save capacity, whatever is connected to it, and its players see close code 1012. So the relay stops itself instead (below). Idle footprint: zero running Machines, billed for stopped root filesystems only. |
| Deploys | `SIGTERM` puts the Machine in draining: no new rooms, existing rooms get `Draining`. Built today: rooms run to completion within `kill_timeout = 300`, which is the Fly maximum and shorter than a match, and Fly Proxy routes no new connection to a stopping Machine, so a socket that drops during a drain cannot come back. Ruled, not yet built: **room handoff** (below). Because the relay does not care about `sim_id`, old and new client builds coexist during a rollout. |
| Footprint | `shared-cpu-1x`, 256 MB. Soft cap 300 rooms / 1500 connections per Machine as a starting point, to be measured. |

```toml
# deploy/fly.toml (shape). `app` is NOT set here: the deploy script passes --app "$FLY_APP".
primary_region = "sjc"
kill_signal = "SIGTERM"
kill_timeout = 300
[[vm]]
  size = "shared-cpu-1x"
  memory = "256mb"
[http_service]
  internal_port = 8080
  force_https = true
  auto_stop_machines = "off"
  auto_start_machines = true
  min_machines_running = 0
  [http_service.concurrency]
    type = "connections"
    soft_limit = 1500
    hard_limit = 2500
```

Deploy mechanics:

- **`deploy/Dockerfile` only copies** a prebuilt static relay binary and the web `dist/` into a minimal base image. All compilation happens in the Nix shell, so the image is reproducible from the pinned toolchain and the remote builder has nothing to compile.
- **`deploy/deploy.sh`** takes `FLY_ORG`, `FLY_APP` and `TOKEN_PATH` from the environment or arguments, runs `FLY_API_TOKEN="$(cat "$TOKEN_PATH")" flyctl deploy --app "$FLY_APP" …`, and refuses to run if any is missing. No org or app name is hardcoded anywhere. The user-wide `flyctl` login is never used and no other app is touched.
- **Gate:** no `fly apps create`, `fly launch` or `fly deploy` until the Concierge has the app layout (one app), `fly.toml`, `Dockerfile`, local verification evidence and the idle footprint above, and the operator has approved the first deploy. Until then the relay is verified locally: two relay processes on different ports with a stub that emulates the replay header.

**To confirm with a half-day spike once the gate opens** (Fly's docs imply but do not state these): a WebSocket upgrade request is replayed to `instance=` and upgrades on the target; an open WebSocket counts as load so the proxy never stops a Machine with live rooms (**wrong**, see below); sibling discovery over `<app>.internal`; cold start from stopped to first byte (expect about 1–2 s).

**The relay stops itself when nobody plays** (`crates/relay/src/idle.rs`). `RELAY_IDLE_EXIT_SECS` sets the wait; unset means never, so tests and local relays stay up.

- A room, a party or an open WebSocket counts as use. A room lives 150 s after its last connection and a party likewise, so players who all dropped at once still find theirs, and the wait starts only after that. A lobby whose players are only away lives 10 minutes, so that a link sent from it leads somewhere. That holds for three such lobbies of one address, and only while 50 places for rooms are free; beyond that the ones with the fewest players go first, then the oldest. Lobbies with large maps wait as long as before when space is short: when less than half of the shared space for files is free, on the Machine or for their address. A lobby that came from another Machine has no known address and counts for the places only.
- Page loads don't count: they would let one request a minute hold a Machine as cheaply as one every few minutes does. A download under way delays the exit by at most 2 minutes.
- The last look and the refusal of new rooms and parties happen under both registries' locks, so nobody can be given a room on a relay that stops. It then stops accepting connections, finishes open answers (5 s at most) and exits 0.
- Fly's docs recommend `auto_stop_machines = "off"` with `auto_start_machines = true` for an app that does this. The default restart policy, `on-failure`, leaves a Machine stopped after exit 0 until the proxy starts it for the next request.
- Fly doesn't document what its proxy does with a request that reaches a Machine as it exits. The page therefore asks once more, a second later, when creating a room or party gets no answer or a 502, 503 or 504. Rooms and parties already reconnect by themselves.
- **Live Trials are counted without names.** When one ends, or everybody has left it, the relay writes one line: `relay: trial rules=leader seats=4 players=2 seconds=97 end=player idle=0 quits=1 knockouts=12 taken=4`. No room code, name or address, only relay rooms, and nothing from a match in one's own tab. `end` is `player`, `idle_player`, `bot`, `draw`, `split` or `abandoned`; idle is who pressed nothing in the first 30 seconds. Knockouts and taken lives come with the players' final votes. `/healthz` adds `trials_standard` and `trials_leader` since the start. `scripts/trial-counts.mjs` makes a table of the lines.
- `/healthz` shows `rooms`, `playing`, `parties`, `sockets` and `idle_s`. A Machine that stays up with `idle_s=0` and no rooms has a counter that is stuck.
- One log line at the start gives the setting, and one at the end says `relay: idle for N s, exiting`. A deploy logs `draining` instead.
- Known edge: a Machine that was already awake and nearly out of time when a deploy starts can stop just before the other one drains. The rooms then find no sibling and run on as far as `kill_timeout` allows. In three deploys on 2026-12-23 the second Machine was replaced 38 to 46 s after the step that starts them all.

**Room handoff on drain** (ruled, not yet built). A draining Machine moves each room to a running sibling, relay to relay, with no protocol change:

- `RoomCore::export(now)` serialises the whole room (lobby, seats with their tokens, config, log, blobs, turn and hash state), without connections and with deadlines stored as time remaining. `RoomCore::import(cfg, bytes, now)` rebuilds it with every seat unowned and the leave grace and turn deadline restarted. Both are pure and live in `proto`. The bytes carry a handoff version and `PROTO_VERSION`; a sibling on a different version refuses.
- The draining Machine posts the export to `POST /internal/adopt` on a sibling that is not draining, on the private listener only. The body holds seat tokens: it is never logged and never leaves the private network. The sibling registers the room before it answers 200.
- On 200 the draining Machine deletes the room and closes its sockets. Clients are then in the ordinary reconnect path: `Hello` with their token and `resume_seq` reaches any routable Machine, which finds the new owner through `/internal/owns` and replays. A cached owner must be confirmed with one `/internal/owns` probe before a replay, so a stale cache cannot send a client to the Machine that gave the room away.
- When: lobby rooms at once. A room in play at its next turn-hash quorum, or 20 s after `SIGTERM`, whichever is first. From the export on, the draining Machine handles no further message for that room.
- If every sibling refuses or none is running, the room stays and runs to `kill_timeout` as today. On an ambiguous result (timeout after sending) the draining Machine still deletes the room: it is going away regardless, and two owners are worse than none.
- The deploy script must leave a running sibling to hand off to. With scale to zero the usual state is one running Machine, so `deploy.sh` starts every Machine before `flyctl deploy`; they stop again when idle. To confirm on the live app: a rolling deploy replaces one Machine at a time and the other stays routable.

Phase 2, not needed for launch: **room resurrection.** Because clients hold the full log, any quorum of them can re-create a room on another Machine or on a P2P host by presenting matching `(room, log length, last turn hash)`. Handoff covers planned stops; resurrection would add Machine crashes, the edge above and relay-to-P2P failover. If it is built: no unilateral resurrection (a strict majority of living seats, and both seats of a duel); seat ownership is proved by a token preimage against a per-seat hash in `LobbySeat`, and that hash must be a cryptographic one (SHA-256, not `xxh3`), with no shared secret on the Machines.

### 4.6 Peer-to-peer fallback

Since 2027-01-01 the game doesn't offer to host such a room: `P2P_HOST_OFFERED` in `crates/ui/src/model/mod.rs` is off. Joining with a link or a code still works, and everything below stays built and tested. `?p2p_host=1` shows the button for the walk `scripts/ui-walk.mjs --p2p`.

- **Topology:** star. The host's tab runs `RoomCore` in-process; guests connect over `RtcWeb`; the host's own client uses `Loopback`. The protocol above is unchanged.
- **Signaling with no server:** the host creates one invite per guest: an SDP offer with all ICE candidates gathered (non-trickle), in a link fragment. The guest's page produces an answer code that the guest sends back by any chat channel and the host pastes. Two copy-pastes per guest. A code is not the SDP text: `net::signal` packs only what a data-channel session needs (ICE credentials, DTLS fingerprint and role, SCTP port, up to 12 UDP candidates) as bytes, base64url, with a checksum that catches a truncated paste (`bsp1-invite-…`, `bsp1-answer-…`, about 130 to 170 characters), and rebuilds a minimal SDP on the other side. Every string field is checked against the SDP token character set on decode, so a pasted code cannot inject SDP lines. The checksum is for paste errors only; the peer is authenticated by the DTLS fingerprint in the code, which is as trustworthy as the channel the code was sent over.
- **NAT traversal:** a configurable STUN list. `RtcConfig::default()` is empty (host candidates only: tests, same machine, same LAN); the shipped client uses `RtcConfig::public()`, one public STUN server. There is no TURN, so some pairs behind symmetric NATs will not connect. A code is produced after at most about 3 s of gathering, so a dead STUN server cannot hold it back.
- **What P2P reveals:** the STUN server sees the player's public IP address; an invite or answer code contains its maker's network addresses; and the host and each guest learn each other's IP address. None of this happens in relay, hot-seat or bot play: a peer connection is created only when a player opens `modal.p2p_host` or `modal.p2p_join`. The modals should say that a code is for people you trust.
- **Limits accepted for v1:** the match ends if the host leaves (no host migration); a P2P `Session` never opens a second transport, because a new link needs a new copy-paste exchange, so a guest whose link closes, or stays silent for the 10 s leave grace, fails with `Failure::HostLeft` (`toast.lobby.host_left`), and the host logs that guest's seats as `SeatLeft` by the usual rule; native desktop P2P is out of scope (native clients are headless bots that use WebSocket or Loopback).
- When the relay is up it can carry the offer/answer exchange automatically; that is an optimisation, not a dependency.
- **Transport priority is relay first, P2P as fallback** (operator decision). UA §3.4 matches: the transport badge has four states (`Relay`, `P2P Fallback`, `Local`, `Reconnecting`), and the invite and answer exchange above is `modal.p2p_host` and `modal.p2p_join`, covered by Suite B.
- Hot-seat and versus-bot play need no network at all and are the true zero-infrastructure modes. For the game to outlive the relay, the static bundle must also be published somewhere that does not sleep or die (§9, O4).

### 4.7 Party layer

The contract is `docs/handoff/hub-spec.md` §4; this is the architectural summary.

- **A second layer beside rooms.** `PartyCore` is a pure state machine in `proto`, like `RoomCore`, hosted by the relay under a party code. A client in a party holds a **second WebSocket** (`GET /ws/party?party=<code>`) that stays open across the hub, crafting, practice and matches. The party announces room codes and signs room challenges for connected members of its current game.
  Party protocol 3 reports summary presence and a Live Trial watch window. At the start
  of a match, the creator forwards a ticket with `OfferWatch`. The party server
  derives a room key from its private seed and installs it over the private listener. Only confirmation
  by the room enables signing. The ticket binds the room to one key. Repeating that key is safe.
  `SignWatch` allows four signatures per member, then one more per five seconds. New members
  share four first signatures, with one restored per minute. A watcher reconnects and proves
  membership again. The private handoffs preserve the room's ticket, key and creator token,
  and the party's seed, confirmed room, pending offers and allowances.
- **Its own wire version.** Party frames are versioned by `PARTY_PROTO_VERSION` (and the drain export by `PARTY_HANDOFF_VERSION`), checked in `PartyHello`. They never travel on a room socket, and the room `PROTO_VERSION` does not move for party changes.
- **No account and no storage.** A member is a 16-byte token and a display name. The 13-character Crockford party code is derived from a 16-byte party secret with `blake3`, so a relay with no memory of a party can check that whoever revives it held the secret (`POST /api/parties/revive`, or the first `PartyHello` carrying the secret). Tokens and secrets are compared in constant time (`subtle`), redacted in `Debug` and never logged; logs carry a short hash of the code.
- **A kick rotates the code and secret.** The old code is retired, not freed: the party keeps its last 8 and the relay answers for them, so a member who was offline returns by token and nobody can revive an old code while the party lives.
- **It reuses §4.5 unchanged:** owner discovery (`/internal/owns?party=`), `fly-replay` to the owning Machine, export and import on drain (`/internal/adopt?party=`, private listener only), host entropy, the 100 ms pump. Two Machines that revive the same party resolve in favour of the lower Machine id, re-checked periodically.
- **Limits:** 8 members; 4 KiB frames; per-address limits on creation, connection and failed joins (IPv6 keyed on its /64); a party nobody joins is dropped after 30 s; a socket that has not completed `PartyHello` is closed after 10 s.
- **Relay only.** There is no peer-to-peer party; P2P rooms (§4.6) stay available for direct matches.

---

## 5. LLM-playable interface

### 5.1 Principles

- An LLM seat is a normal seat. Its decisions compile to the same `TickInput` stream a human produces, through **controllers** in `agent` (pure functions of sim state and the current macro action, evaluated every tick). There is one input path, one replay format and no bot-only rules.
- **Built-in bots think in pieces in the client** (`agent::think`). The planners are `async` only to be able to pause, after every previewed shot and rehearsed tick. `Bot::plan` runs one to the end; the client polls it for 8 ms a frame, or two fifths of a frame on a page that is already slow. A `Mind` starts as soon as the sim needs no input: it runs a copy ahead to the bot's first half second, plans for that tick and confirms the world by its state hash. A late plan is replayed once before use, unless nothing has moved. After 2.5 s of its turn a bot settles for a rehearsed plan that beats passing, and after 5 s for the best it has. A plan can therefore depend on the computer, so only the seat's owner makes it and everyone else receives its inputs.
- Thinking is free in headless play: the runner does not tick while an agent decides. Online, the think allowance of §4.3 applies.
- Everything an agent is told is derived from the same tables the sim runs on, including the rules primer (`artificers-cli rules --for-llm`), so prompts cannot drift from behaviour.

### 5.2 Observation

JSON, three detail levels. Token targets: `brief` ≤ 800, `standard` ≤ 3 500, `full` ≤ 8 000.

```json
{
  "v": 1, "turn": 9, "round": 5, "phase": "Action", "you": "W1", "ticks_left": 1200,
  "wind": -0.35, "gravity": 1.0,
  "sudden_death": {"mode": "lava_tide", "starts_round": 8, "active": false},
  "wizards": [
    {"id": "W1", "team": "A", "you": true, "pos": [122, 201], "hp": 84, "hover": 100,
     "grounded": true, "stains": {"Wet": 40}, "status": ["Burning:2"],
     "standing_on": "Wood", "walk_room": {"left": 31, "right": 12}, "below": "Lava, 46 px down"},
    {"id": "W2", "team": "B", "pos": [336, 163], "hp": 100, "stains": {"Oiled": 70}, "status": [],
     "standing_on": "Metal",
     "rel": {"dx": 214, "up": 38, "dist": 217},
     "los": {"clear": false, "blocked_by": "Stone", "at": [190, 188]},
     "near": ["Water 9 px left", "Gunpowder 22 px below"]}
  ],
  "wands": [{"slot": 1, "name": "Ember Dart", "modules": ["SparkBolt", "Trail[Fire]"], "cooldown": 0, "cd": 0, "ready": true}],   // cooldown: turns it rests after a cast; cd: turns left now
  "swift": {"name": "Gust Wave", "cooldown": 1, "cd": 1, "ready": false},
  "hazards": [{"mat": "Fire", "bbox": [130, 196, 150, 204], "cells": 41, "near": "W1, 12 px right"}],
  "skyline": [288, 288, 214, 214, 209, 201, "…64 values: y of the first solid cell per 8 px column…"],
  "map": {"scale": 8, "legend": {".": "Air", "#": "Stone", "w": "Wood", "~": "Water", "L": "Lava", "f": "Fire", "1": "W1", "2": "W2"},
          "rows": ["64 characters per row, 36 rows"]},
  "local": {"center": [122, 201], "scale": 2, "rows": ["48 characters per row, 32 rows"]},
  "events": ["T8 W2 cast Oil Pitcher; impact [131, 203]; 90 Oil released", "T8 W1 took 12 Burn"]
}
```

Design choices behind it:

- **Facts over pictures.** Models misjudge coordinates in ASCII grids, so everything needed to choose a target is stated: relative offsets, line of sight with the first blocker, footing, walkable room, nearby hazards with distance and direction, and hazard regions as bounding boxes with cell counts. The grids are context, not the source of truth.
- **Downsampling by priority, not majority.** Each map character shows the highest-`obs.priority` material present in its block (one cell is enough for hazards), so a one-pixel gunpowder fuse or fire line survives an 8× reduction.
- **One glyph alphabet** (`Material.glyph`) is shared by the LLM maps and the CA test fixtures (§5.5). `content/materials.ron` is the source of truth for it; the legend sent to an agent lists only the glyphs present in that map. Digits are wizards.
- **Events since the agent's last observation** give causal feedback and are the raw material for QA anomaly detection.
- `brief` omits `map`, `local` and `skyline`. `full` adds a 4×-scale map. An optional `image` (PNG, software-rendered from the palette, no GPU) is available for multimodal models.

### 5.3 Actions

A turn is a list of steps; the agent may send them all at once (CD §6's single-command contract) or one at a time with a fresh observation in between.

```json
{"steps": [
  {"move_to": {"x": 140, "y": 198, "max_ticks": 240}},
  {"swift": {"aim_deg": 15.0, "power": 0.8}},
  {"cast": {"wand": 2, "aim_deg": 38.0, "power": 0.75, "retreat": "flee"}}
]}
```

| Step | Meaning |
| :--- | :--- |
| `walk {dir, px}` / `hover {dir, ticks}` / `move_to {x, y, max_ticks}` / `wait {ticks}` | Movement controllers. `move_to` is greedy walk-and-hover and reports where it stopped. |
| `swift {aim_deg, power}` | The utility slot. |
| `cast {wand, aim_deg, power, retreat}` | Ends `Action`. `retreat` is `flee`, `left`, `right`, `hover_left`, `hover_right`, `stay` or `{to: [x, y]}` and runs as a controller through `Retreat`. |
| `end_turn` | Pass. |

- Degrees are quantised to 0.1°, power to 1 %.
- Every step returns `{ok, reason?, ended_at?, events}`. Rejections are specific ("wand 3 is on cooldown for 2 more turns") and never crash or desync. After three rejected submissions or a think timeout the seat passes, and the lapse is counted in the results.
- **Aim assistance is a per-seat setting,** not a game rule: `none`; `preview` (the same first 0.6 s trajectory a human sees, CD §5.2); `solve` (candidate angle/power pairs for a target, found by searching over longer previews). Default `preview`; `solve` exists so weaker models still exercise mechanics.
- **The sim owns the preview** (`Sim::preview_shot`), so the HUD arc, the bots and the LLM tools cannot drift from the spell compiler. It is pure (`&self`, no events, not hashed) and uses the same launch and per-tick projectile step as the tick pipeline, never a second implementation. It follows the lead projectile only, against the world frozen as it is now: terrain, wizards and wind do not change, and child casts are not followed. Under those conditions it equals the real flight tick for tick, which a property test in `sim` checks. How many ticks a caller may ask for is policy and lives in `agent`: 36 for the HUD and `preview`, more for `solve`.

### 5.4 Harness and batch runner (`artificers-cli`)

| Command | Purpose |
| :--- | :--- |
| `artificers-cli run --level L --seat a=llm:cfg.toml --seat b=bot:heuristic --seed 7` | One match, any mix of seat kinds: `llm:`, `bot:random`, `bot:heuristic`, `stdio:<cmd>`, `replay:` |
| `artificers-cli batch matrix.toml --out runs/<id> --parallel 8` | Cross product of models × levels × spellbooks × seeds; per-model concurrency limits; resumable |
| `artificers-cli serve --stdio` | JSON-RPC 2.0 over stdin/stdout, one line per message, for any external agent framework |
| `artificers-cli join <room-url> --seat llm:cfg.toml --token <hex>` | A headless lockstep client in a live relay room |
| `artificers-cli replay verify\|bisect\|render\|bless` | Re-simulate and compare hashes; find the first divergent tick between two builds or targets; render frames; regenerate goldens |
| `artificers-cli rules --for-llm` | Generate the rules primer from content tables |
| `artificers-cli fuzz --matches 10000` | Random-input matches with all invariants on |
| `artificers-cli ui walk [suite…]` / `artificers-cli ui crawl --seed N --steps M` | Headless UI-walking suites and the random UI crawler (§10) |

- JSON-RPC methods: `match.create`, `obs.get {detail}`, `turn.act {steps}`, `aim.preview`, `aim.solve`, `match.result`, `replay.save`; notifications `turn.begin` and `match.end`.
- The `llm:` seat adapter speaks the OpenAI-compatible chat-completions tool-calling shape, which covers most hosted and local models through one code path. Config: `{base_url, model, key_file, temperature, max_tokens, assist, detail}`. **Keys are read from a file path outside the repo and never logged.**
- Per match the runner writes `replay.artreplay`, `transcript.jsonl` (every observation, action, latency and token count) and `result.json` (outcome, turns, damage by source, self-KOs, rejected actions, invariant violations, phase-cap hits, tick-time percentiles). `summary.json` aggregates the batch.
- **Anomaly detectors** over results flag matches worth a human look: hit the turn cap, no damage for N turns, `Chaos` cap reached repeatedly, a wizard stuck or oscillating, an agent that only passes.

### 5.5 Invariants and desync checks

| ID | Check | Where |
| :-: | :--- | :--- |
| INV-1 | Same replay, same build, two runs → identical per-turn hashes | CI, every batch match (cheap) |
| INV-2 | **Cross-target:** native versus the sim compiled to `wasm32-wasip1` under `wasmtime` → identical hashes on the golden replay corpus | CI gate |
| INV-3 | `restore(snapshot(s))` hashes equal to `s`; snapshot + log tail equals full replay | CI, fuzz |
| INV-4 | Every cell has a valid material and an `aux` in range; flags legal for the material; no `MOVED` flag set at the end of a tick | every tick in fuzz, every turn otherwise |
| INV-5 | HP, hover and stain gauges within bounds. Spell cooldowns within 0..=12 turns and 0..=3600 live ticks | every tick |
| INV-6 | No living wizard overlaps solid cells for more than 30 consecutive ticks | every tick |
| INV-7 | Phase durations within caps; a match ends within the configured round limit | per phase / per match |
| INV-8 | Bodies ≤ 256; effect queue drains within 600 ticks; flood-fill budgets respected | every tick |
| INV-9 | `sim` never panics on arbitrary `TickInput` streams and arbitrary valid `MatchInit` | fuzz |
| INV-10 | Tick time p99 within the §2.9 hard limits on the reference corpus | CI perf job |
| INV-11 | Live play: `TurnHash` quorum every turn (§4.3) | relay and P2P host |
| INV-12 | In `Action`, the active wizard has at least one wand with cooldown 0, unless a status forbids casting | every tick |

**Scenario fixtures** are the unit-test format for materials and reactions: a small ASCII grid in material glyphs, a tick count, and an expected grid or assertions. They are readable by designers, writable by LLM implementers and double as executable documentation of CD §2.2.

```
# tests/ca/lava_water_makes_stone.txt
seed 1
~~~~
LLLL
####
ticks 120
expect count(Stone) >= 6
expect count(Lava) + count(Water) <= 2
```

### 5.6 Browser bridge

The wasm client exports the §5.2/§5.3 surface on `window.__artificers_game` (observe, act, state hash). Browser-driving QA agents can therefore play through the real client, real renderer and real relay, and the result can be checked against the same invariants. The UI surface is a second bridge, `window.__artificers_ui` (§10).

---

## 6. NixOS toolchain

Bevy 0.20 needs rustc ≥ 1.97.1 and `nixos-26.05` ships 1.95.0, so the toolchain comes from `rust-overlay` pinned by `rust-toolchain.toml`. One toolchain for everything anyone acts on; record `rustc --version` beside benchmark and determinism results.

```toml
# rust-toolchain.toml
[toolchain]
channel = "1.97.1"            # minimum for Bevy 0.20; raise deliberately, never implicitly
components = ["rustfmt", "clippy", "rust-src"]
targets = ["wasm32-unknown-unknown", "wasm32-wasip1", "x86_64-unknown-linux-musl"]   # musl: the static relay binary
```

```nix
# flake.nix (shape; verify attribute names when scaffolding)
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
    rust-overlay = { url = "github:oxalica/rust-overlay"; inputs.nixpkgs.follows = "nixpkgs"; };
  };
  outputs = { self, nixpkgs, rust-overlay }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system:
        f (import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; }));
    in {
      devShells = forAll (pkgs:
        let
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          common = [ rust ] ++ (with pkgs; [ pkg-config clang mold cargo-nextest wasmtime jq ]);
          bevyLibs = with pkgs; [ alsa-lib udev vulkan-loader wayland libxkbcommon
                                  xorg.libX11 xorg.libXcursor xorg.libXi xorg.libXrandr ];
        in {
          # Full shell: native windowed client, web build, deploy.
          default = pkgs.mkShell {
            packages = common ++ (with pkgs; [ trunk wasm-bindgen-cli binaryen brotli flyctl
                                               nodejs playwright-driver.browsers ]);   # browser UI walker, §10
            PLAYWRIGHT_BROWSERS_PATH = "${pkgs.playwright-driver.browsers}";
            buildInputs = bevyLibs;
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath bevyLibs;
          };
          # Lean shell: sim, harness, relay, CI. No graphics or audio libraries.
          headless = pkgs.mkShell { packages = common; };
        });
    };
}
```

| Concern | Approach |
| :--- | :--- |
| `wasm-bindgen` version lock | The CLI must equal the crate version in `Cargo.lock`. `nixos-26.05` carries versioned attributes (`wasm-bindgen-cli_0_2_93` … `_0_2_126`; the unversioned one is 0.2.121): pin the crate with `=` to one of them and use the matching attribute in the flake. A check script fails the build on mismatch. |
| Trunk on NixOS | Trunk's downloaded tool binaries do not run on NixOS. Set `[tools] wasm_bindgen` and `wasm_opt` in `Trunk.toml` to the versions on `PATH` so Trunk uses them. |
| Fast native builds | `mold` via `clang` in `.cargo/config.toml`; `[profile.dev] opt-level = 1`, dependencies and `sim` at `opt-level = 3`; Bevy `dynamic_linking` behind a cargo alias for native client iteration. |
| Fast inner loop | Most work happens in `sim`, `agent` and `harness`, which do not compile Bevy. `nix develop .#headless` plus `cargo nextest` is the default loop; scenario fixtures run in milliseconds. |
| Web release profile | `[profile.web]` inherits release: `opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, then `wasm-opt` and brotli. Bevy with `default-features = false` and only the 2D, UI, text, PNG, audio and `webgl2` features. |
| Determinism gate | `cargo build -p harness --target wasm32-wasip1`, run the golden corpus under `wasmtime`, compare with native (INV-2). |
| Relay image | Static `musl` relay binary and the web `dist/` are built in the Nix shell; `deploy/Dockerfile` only copies them (§4.5). |
| Fly access | `deploy/deploy.sh` with `FLY_ORG`, `FLY_APP`, `TOKEN_PATH`; never the operator's login; gated on Concierge and operator approval (§4.5). |
| Browser UI walker | Playwright with the Chromium from nixpkgs (`PLAYWRIGHT_BROWSERS_PATH`); the npm `playwright` version must match the nixpkgs driver version. WebGL2 runs on software GL in headless Chromium. |
| Heavy builds | Local WASM builds are fine while the 1-minute load stays under about 12; otherwise offload with `fly-dispatch`. |

---

## 7. Build plan for parallel implementers

One serial scaffold step, then independent tracks in separate worktrees, then integration. Each unit ends with something that runs.

**U0. Scaffold (serial, one implementer, first).** Flake, toolchain pin, workspace with all nine crates created and their dependencies declared, lints, CI skeleton. U0 also lands the **shared contract types as compiling stubs**, because they are what lets the tracks run in parallel:

- `sim`: `Cell`, `TickInput`, `Act`, `MatchInit`, `MatchConfig`, the spellbook wire types, `TombstoneMask`, `Tables`, `SimEvent`, `TickStats`, `Needs`, the `Sim` method signatures of §2.3, and a trivial sim that passes INV-1 and INV-2.
- `content`: the schema structs of §3, the table compiler's signature and `resolve`.
- `proto`: message and log-entry enums of §4.4, including `MatchStart` and `BlobHash`.
- `ui`: `UiSnapshot`, `UiNode`, `UiAction`, `UiEffect` and the id registry of §10.

After U0, **adding or upgrading a dependency is a serialised change** made on the main line and merged into the tracks, so `Cargo.lock` and `flake.lock` never conflict between worktrees.

| Track | Units, in order | Needs | Independent of |
| :--- | :--- | :--- | :--- |
| **A. Sim core** (critical path) | A1 grid, CA, hash, snapshot, scenario fixtures, Phase 1 materials. A2 bodies, wizards, turn machine, one wand. A3 spell compiler, effects, statuses, sudden death. | U0; data from B | C, D, F, G |
| **B. Content and UGC** | B1 RON loading, validation, table compile, Phase 1 data with Neon. B2 level/skin/spellbook codecs and validators. | U0 | everything but the `Tables` shape |
| **C. Client render** | C1 render spike (§2.8) on a synthetic animated grid. C2 world pass with auto-shading, sprites, camera. C3 light pass, backdrop, rain, post. | U0; A1 to show a real world | A2+, D, F |
| **D. UI** | D1 `ui` model: all screens, modals, validation, error nodes; headless walker; Suites A, C, D, E against stub services. D2 `bevy_ui` view and theme. D3 browser walker and Suite B, F. | U0; D2 needs C1's app shell; D3 needs integration | A, F, G until D3 |
| **E. Agent and harness** | E1 observation, actions, controllers, heuristic bots. E2 `artificers-cli run`, `serve`, `batch`, `replay`, `fuzz`, LLM seat. | A2 | C, D, F |
| **F. Netcode** | F1 `RoomCore`, `Lockstep`, codec, Loopback, property tests with a fake sim. F2 WebSocket transports, relay binary, local two-relay routing test. F3 P2P transport and manual signaling. | U0 (only `TickInput` and the hash type) | A internals, C, D |
| **G. Audio** | G1 audio director, voice budgeting, null backend with a command log. G2 WebAudio backend and the patches of UA §2. | U0 (`SimEvent`, `TickStats`) | A internals, C, D, F |

Suggested waves:

1. **Wave 1 (after U0):** A1, B1, C1, D1, F1, G1 in parallel. Six implementers with no shared files beyond the contracts.
2. **Wave 2:** A2 then A3 (same implementer), C2, D2, E1 (once A2 lands), F2, B2, G2.
3. **Integration 1: local playable.** Hot-seat and versus-bot duel in the browser through `Loopback` `RoomCore`, with the real HUD. Suite F passes headless and in the browser. This is the first build the operator can play.
4. **Integration 2: online.** Relay rooms end to end locally, Suite B, an LLM seat joining a room. Fly spike and first deploy when the gate opens (§4.5).
5. **Wave 3:** C3, E2 batch QA across models, F3, remaining Phase 2 content.

The contract types will need changes once real code meets them. Changes go through one owner (the PM or whoever they name), land on the main line first, and are announced to the tracks.

---

## 8. Notes for the creative lead (schema fit)

All mechanics in CD §1–§4 and the UI map in UA Part III fit the architecture. Points where the tech shapes or questions the design:

| # | Item | State |
| :-: | :--- | :--- |
| N1 | *Thunderhead* summed to 11 points against a cap of 10. | **Resolved** by Neon: rebuilt as a 10-point wand |
| N2 | *Miasma Canister* had a trigger with no delivery before it, which the grammar in §3.4 rejects. | **Resolved** by Neon: an explicit `Canister` delivery (1 pt, 5 mana, no damage). In data it is a `Lob` with zero damage and no blast, so it needs no new code kind. |
| N3 | Unsupported terrain floats in Phase 1; Phase 2 collapse crumbles to rubble powder. Nothing rotates or topples (§2.5). | **Agreed** by Neon |
| N4 | `TurnIntro` and `TurnResolve` are real sim ticks (the world keeps burning) and are not skippable; "instant in headless" is achieved by running unthrottled. | **Agreed** by Neon |
| N5 | *Vine Grapple* is a straight reel-in toward the anchor; a pendulum swing would need a rope constraint and is deferred. | **Agreed** (CD §3.3) |
| N6 | Bodies do not displace liquid; splashes are cosmetic. | **Agreed** by Neon |
| N7 | Levels are painted in materials only; no custom per-pixel colours except the tombstone decal. | **Agreed** by Neon |
| N8 | Alchemy Lab is single-player in v1; the turn-leader model has no second simultaneous input source. | Matches UA §3.3 |
| N9 | Phase 1 is 17 materials (`Air`, 13 core, 3 by-products), per CD §7. | **Resolved** by Neon |
| N10 | LLM turns may be multi-step with observations in between, a superset of CD §6. | **Agreed** by Neon |
| N11 | Transport priority: relay primary, P2P fallback, with dedicated P2P host and join modals for the invite-link flow. | **Resolved** by Neon (UA §3.4) |
| N12 | `select.create.visibility = Public Room` and "Instant Matchmaking" need a room directory. The prototype supports private rooms by code or link, and Quick Duel starts a local bot match. A public list can be added later by aggregating over sibling Machines. The select stays in the UI with `Public` disabled and a visible reason. | **Agreed** by Neon |
| N13 | "Host leaves" (UA §3.4): in relay rooms the admin role migrates and the room continues; in P2P rooms the room ends with `toast.lobby.host_left`. | **Agreed** by Neon |
| N14 | The Spellforge test box and the World Canvas physics test are separate small `Sim` instances, so they cost nothing architecturally. Sandbox-only operations (live paint, spawn dummy, no cooldowns) are inputs that only `Sandbox` mode accepts. | Supported |

---

## 9. Provisional decisions to revisit at the first playtest

Per the operator's instruction these are decided, not blocked on. Each is listed with what would make it worth reopening.

| # | Decision in force | Reopen if | Owner |
| :-: | :--- | :--- | :--- |
| O1 | Deterministic lockstep, integer-only sim (D1). **One-way door:** this is the one decision that cannot be cheaply changed after the sim is written. | Only before track A2 starts. | Operator |
| O2 | No rotating rigid bodies; float-then-crumble terrain (D5). | Playtests show the "structure topples" fantasy is missed. | Lead + Neon |
| O3 | P2P by copy-paste invite codes, public STUN, no TURN (D9). | Too many pairs fail to connect; the alternatives are third-party trackers or a TURN server. | Operator |
| O4 | The relay serves the static client. Nothing is published elsewhere yet, so the game does not yet outlive the relay; that needs a static-hosting choice and a remote, which I did not create. | Before any public launch. | Operator |
| O5 | No accounts, persistence, ranked play, public room list or UGC gallery (D8). Local saves use browser storage. | Product direction. | Operator |
| O6 | Bevy 0.20.1, WebGL2-only, `bevy_ui` drawing the `ui` model. | The render spike or the UI view fights Bevy badly. | Lead |
| O7 | One Fly app, `sjc`, org and app name supplied at deploy time. | — (needs the names and a token path before the first deploy) | Operator via Concierge |

---

## 10. UI architecture and UI-walking QA

The contract comes from UA Part III: every interactive node has a `UiQaId`, every screen publishes a snapshot, every blocked action surfaces an `err.*` or `badge.*` node, and six suites (A–F) must pass headless and in the browser.

### 10.1 Model and view (D11)

```
            UiAction ──►  ┌───────────────┐ ──► UiEffect (connect, save, start match, copy, play sfx …)
 (click, type, key, drag, │  ui::UiModel  │           executed by the shell, results come back as UiActions
  Tick(dt), service events)│  pure, no I/O │
                          └──────┬────────┘
                                 ▼ view()
                           UiSnapshot  ──►  client: bevy_ui entities (one per node, tagged with its QaId)
                                       ──►  walkers and `window.__artificers_ui`
```

- **`UiModel`** holds the whole interface state: `Screen` (`Title`, `LobbyRoom`, `Spellforge`, `WorldCanvas`, `PixelWardrobe`, `Match{mode}`), the modal stack, toasts, focus, every form field, and editor documents (the spellbook being edited, the level blueprint, the skin). It is plain data and `Clone`.
- **`update(&mut self, action) -> Vec<UiEffect>`** is the only way state changes. It never reads a clock, storage or the network. Time arrives as `Tick(dt)`, service results as actions (`RoomJoined`, `JoinFailed(code)`, `Saved`, `HudFacts(..)`).
- **`view(&self) -> UiSnapshot`** is a pure function. The Bevy view reconciles its entity tree against it each frame and translates pointer and keyboard input on those entities back into `UiAction`s. The view owns layout, styling, animation and nothing else.
- **Shells** execute effects. The browser shell uses real services (transports, `localStorage`, clipboard, WebAudio). The headless shell uses in-memory storage, a `Loopback` `RoomCore`, a scripted fake relay for error paths, and the null audio backend.
- Rejected actions are part of the model: `update` sets the matching `err.*` node, so "zero silent failures" (UA §3.1) is a property the walker can check mechanically.

```rust
pub struct UiSnapshot {
    pub active_screen: QaId,
    pub open_modals: Vec<QaId>,
    pub nodes: BTreeMap<QaId, UiNode>,      // visible nodes only
    pub settled: bool,                      // no transition, pending effect or toast timer outstanding
}
pub struct UiNode {
    pub role: Role, pub label: String, pub enabled: bool, pub selected: bool,
    pub value: Option<String>, pub error_text: Option<String>,
    pub bounds: Option<Rect>,               // filled in by the view; None in headless
}
```

- **Id registry:** every `UiQaId` in UA Part III is declared once in `ui::ids` (indexed families like `btn.hud.wand.<0..3>` are declared with their range). Constructing a node with an undeclared id is a compile error or a test failure. The registry is the denominator for coverage.
- **Canvas nodes** (`canvas.forge.testbox`, `canvas.wardrobe.grid`, the level canvas, the match world) are single nodes with coordinate-addressed actions (`paint`, `click_at`, `drag_path`) in the canvas's own pixel space, plus read-outs a test can assert on (cell material at a point, a state hash).
- **HUD nodes** are filled from a `HudFacts` struct derived from the sim each frame (`hud.phase`, timers, wand cooldowns, hover, wind, per-wizard HP and stain), so the HUD is walked exactly like a menu.
- **Persistence** goes through a `Storage` effect (settings, custom spellbooks, maps, skins): `localStorage`/IndexedDB on the web, a directory natively, a map in tests.
- **Layout mode** is model state: `LayoutMode::{Desktop, CompactTouch}`, reported in `UiSnapshot.layout` (default `Desktop`). The host sets it with `HeadlessShell::set_layout`; it is not a `UiAction`, so no walker or crawler step can toggle it by accident. Setting it is legal at any time, changes visibility only, and releases every hold. The client chooses: an explicit override first (URL `?layout=compact_touch|desktop`, bridge `cmd({"layout": "compact_touch" | "desktop" | null})`, null meaning auto), otherwise `CompactTouch` when `(pointer: coarse)` and the short side is at most 520 CSS px, or when the viewport is at most 960×480 CSS px. In `CompactTouch` the view lays out against the real viewport at `UiScale(1.0)`, inside the safe-area insets.
- **Scope.** Every registered id has a `Scope` (`Both`, `Desktop`, `CompactTouch`; default `Both`). Coverage is counted per layout: the desktop run owes `Both + Desktop`, the compact run owes `Both + CompactTouch`. Editors that are gated on phones (World Canvas, Pixel Wardrobe) are `Desktop`; the gate panel and the touch controls are `CompactTouch`.
- **Held controls** are `Role::Hold` nodes with ids under `hold.*` (`hold.hud.touch.left`, `.right`, `.hover`), driven by `UiAction::Hold { id, down }`. A hold that is down shows as `selected` and sets its bit in `HeadlessShell::held()` (the `sim::buttons` bits), which the client ORs into the local input. Holds release on a screen change, an opened modal, a disabled pad and loss of focus. Because they pass through the model, a headless suite can hold a control, advance the clock and assert that the wizard moved. Tap controls stay ordinary buttons. Aim gestures are client input on `canvas.hud.world`; `TickInput` is the same on every device.
- **Shell elements** live in the DOM, outside the model and the registry, because they must work when the renderer cannot: the portrait gate, the keyboard bar (a real `<input>`, since a canvas never raises a phone keyboard) and the context-lost overlay. The keyboard bar is focused inside the browser's touch handler, by a JS listener that hit-tests input rectangles the view publishes each layout, because iOS ignores a focus that arrives a frame later; its text returns as `UiAction::Type`. It is used for touch pointers in either layout. JS here holds no game state, as with audio (§11.2).
- **Lifecycle on the web.** On `webglcontextlost` the context-lost overlay offers a reload; the reload rejoins a relay room from the stored seat token. After startup, the idle Lab without a stored seat and relay rooms or matches whose current non-watching seat matches the stored room and token reload on context restoration within ten seconds or on return to the foreground. The button stays available while waiting. Automatic reload requires a verified session storage write and is limited to once per tab in two minutes. Editors, including Feedback and the Runic Anvil, keep manual reload to avoid silently discarding edits. A screen wake lock is held in a lobby room and in a match and re-requested when the page becomes visible. Local and P2P matches do not survive a reload.

### 10.2 Walkers

| Walker | Drives | Input path | Catches | Runs |
| :--- | :--- | :--- | :--- | :--- |
| **Headless** (`artificers-cli ui walk`) | `UiModel` + headless shell + real `sim` | `UiAction`s by QA id | Flow logic, validation, error states, state leaks between screens, dead ends | Every commit, seconds |
| **Browser** (`tests/ui/runner.mjs`, Playwright) | The real wasm client in headless Chromium, against a local relay | **Real pointer and keyboard events** at each node's `bounds`, read from `window.__artificers_ui.snapshot()` | Everything above plus view/model drift, hit-testing, focus, layout overflow, rendering crashes, real transports | Every merge to the main line, minutes |
| **Crawler** (`artificers-cli ui crawl --seed N --steps M`) | Headless model | Random enabled actions | Panics, unreachable-exit states, enabled controls that do nothing | Nightly and in fuzz runs |

- **One suite definition, two interpreters.** A suite's `setup` may name a `layout` and a `viewport`; without them it runs in `Desktop` at 1280×720, which is how Suites A–F stay untouched. The phone suites live in `tests/ui/mobile/` with `"layout": "compact_touch"` and run at 844×390 and 800×360; they add a `{"do": "hold", "id": …, "down": true}` step. Suites A–F live in `tests/ui/suite_*.json` as steps: `{"do": "click", "id": "btn.title.spellforge"}`, `{"do": "type", …}`, `{"do": "key", …}`, `{"do": "drag", …}`, `{"do": "canvas", …}`, `{"expect": {"screen": …}}`, `{"expect": {"node": …, "enabled": false, "error_text": …}}`, `{"wait": {"settled": true}}`. The Rust walker and the roughly 150-line Playwright runner interpret the same files, so the suites cannot drift apart.
- **Waiting is by condition, never by sleep:** walkers wait for `settled` or for a named node state, with a timeout that fails the step.
- **Bridge:** `window.__artificers_ui` exposes `snapshot()`, `act(action)` and `coverage()`. The browser suites use real input; `act` exists for debugging and for agents that cannot move a pointer.
- **Screenshots:** the browser walker saves one per screen, modal and error state under `runs/ui/<run>/`, named by QA id. They are the input for visual review by vision-capable agents and for later golden-image tests once the art settles.

### 10.3 UI invariants

| ID | Check | Walker |
| :-: | :--- | :--- |
| UI-1 | Suites A–F pass | Headless and browser |
| UI-2 | **Coverage:** every id in the registry was visible at least once, and every enabled actionable node was activated at least once, across the suites, counted per layout against each id's `Scope` (§10.1). Exemptions are an explicit allowlist with reasons. | Headless (reported), browser (reported) |
| UI-3 | Every action the model rejects leaves a visible `err.*` or `badge.*` node naming the reason | Headless, crawler |
| UI-4 | From any reachable state, `screen.title` is reachable in at most 6 actions | Crawler |
| UI-5 | No enabled actionable node is a no-op (state and effects both unchanged) | Crawler |
| UI-6 | Returning to `screen.title` after any suite leaves no leaked state: no open modal, no live room, no running sim, editors closed | Headless |
| UI-7 | Browser `snapshot()` equals the headless snapshot for the same action sequence, ignoring `bounds` | Browser |
| UI-8 | Every visible node's `bounds` lies inside the viewport and actionable nodes do not overlap, at 1280×720 and 1920×1080. In `CompactTouch`, at 844×390 and 800×360: also inside the safe-area insets, and every actionable node is at least `ui::MIN_TOUCH_TARGET` (44 CSS px) on each side | Browser |
| UI-9 | Settings and saved documents survive a page reload | Browser |
| UI-10 | No console error or panic during any suite | Browser |

Gameplay inside Suite F uses the same deterministic sim, so its match is replayable: the walker saves the replay alongside the screenshots.

---

## 11. Art and audio hooks

Neon owns the look and the sound (UA Parts I–II). The architecture's job is that every colour, ramp, shader constant and synth patch is **data Neon can change without touching Rust**, with hot reload in the native client.

### 11.1 Visual hooks

| Hook | File | Drives |
| :--- | :--- | :--- |
| Material ramps | `materials.ron` `render:` block: 3-tone ramp, alpha, emissive colour and strength, edge style, animation | The material LUT texture. A cell's `shade` byte selects the tone. Colour-blind variants are alternate LUT rows. |
| Shading constants | `render.ron`: top rim %, under-shadow %, inner-occlusion depth and %, wet-sheen neighbours, bloom radius/strength/flicker Hz, vignette, grain | Uniforms of the world, light and post passes (UA §1.3). |
| UI theme | `theme.ron`: the `noir.*` colour tokens, fonts, 9-slice frames, spacing | The `bevy_ui` view. The model never mentions a colour. |
| Backdrops | `themes/<name>/`: parallax layers and rain parameters per map theme | Backdrop pass. |
| Shaders | `client/assets/shaders/*.wesl` | World, light, backdrop, post. |
| Sprites | Built-in skins, toad, props and icons as indexed PNGs in the UGC skin format | Sprite atlas. |

Pass order: backdrop (parallax, rain) → world (cells with alpha over the backdrop, auto-shading) → sprites → light (quarter-resolution emissive blur, additive) → post (vignette, grain) → UI.

- **Rain that stops under roofs** needs the highest solid cell per column. That is the same "skyline" the LLM observation uses (§5.2); the client uploads it as a 512×1 texture each frame.
- **Inner occlusion** ("solid ≥ 3 px deep", UA §1.3) is four extra neighbour fetches at distance 3 in the world shader.
- Every Settings toggle in UA §3.9 (bloom, rain, grain, screen shake, reduced flash, colour-blind mode, outline width, integer scaling) maps to one uniform or one LUT switch.

### 11.2 Audio hooks

```
SimEvent (discrete) ─┐
TickStats (continuous)├─►  AudioDirector  ──► AudioCommand ──►  AudioBackend
UiEffect::Sfx ───────┘    (voice caps, ducking,               ├─ WebAudio (JS snippet): the shipped backend
                           pan from camera, buses)            └─ Null: records commands (native, headless, tests)
```

- **`audio.ron`** holds the patches of UA §2.2–§2.4 as data: layers of oscillator or noise source, filter, envelope and pitch sweep; the voice cap and bus per patch; the continuous loops and which `TickStats` counter modulates them; the mapping from `SimEvent` kinds, reaction `sfx` classes and UI actions to patches.
- **Who owns what:** the director section of `audio.ron` (event and class mappings, voice caps, buses, ducking) is read by the `audio` crate; the synth layers are read by the client's WebAudio backend.
- **`sfx` class names are owned by `content`**, not by `audio.ron`: one ordered list in the content pack defines them, the compiler turns a reaction's `sfx` name into its index, and the names travel in `Tables` (`sfx_classes`). The director looks classes up **by name** at load. Class indices are inside `content_hash`, so if `audio.ron` defined their order, a purely cosmetic audio edit would change `sim_id` and split rooms and replays; this way editing `audio.ron` never can.
- **`AudioDirector`** is pure: it turns events and stats into commands, enforcing voice caps and ducking. Because the null backend records commands, tests and the UI walker can assert "this action triggered that sound" without audio hardware.
- **WebAudio only on the web.** The backend is a small JavaScript module bound with `wasm-bindgen` (`inline_js`), because building an audio graph through `web-sys` is far more verbose for no gain. It must stay a dumb executor: it receives `AudioCommand`s and patch data and builds nodes; every decision (which sound, voice caps, ducking, panning) stays in the Rust director, where the null backend can test it. The native client is a development tool and stays silent in the prototype. The browser's autoplay rule is handled by creating the audio context on the first user gesture.
- Audio never feeds back into the sim, so it cannot affect determinism.
