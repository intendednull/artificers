# Terrain-Flux: terrain verbs, live painting and durability: contract spec

Author: Fable (technical designer, `b08eb958`), 2026-12-12, with Neon's (`ae3cb452`) runes,
numbers and UX. Status: **direction approved by the operator, sequencing by the lead, rulings
locked by Neon; nothing built.** Units `TF-1` and `TF-2`, on top of `SB-5` (artificer-spec §14)
and before `Replay-1` reaches players.

## 0. Decisions

Operator (2026-12-12): spells that **create** terrain, **dig** through it and **break** it apart,
at "big and overpowered" scale; **live painting** of terrain in a match; **durability tiers** with
distinct failure modes; building and defence as a first-class playstyle.

| Decision | By |
| :--- | :--- |
| Sixteen runes at `38..=53`, a fourth starter book `Geoclast` (§6) | Neon |
| One stamp helper, shapes × cell rules (§2); no per-rune cell loops | Fable |
| Beam is `Drill` with data; the shatter disc is a blast mode; no new kind for either | Fable |
| Every terrain remover carries a `power` and stops at the first harder cell (§3) | Fable |
| Pillar, shatter disc and painted strokes run over several ticks (§4, §5) | Fable |
| Painting is one new input, `Act::CastStroke`, with at most 16 waypoints (§5) | Neon, Fable |
| A plain `Act::Cast` on a Paint slot paints a straight stroke, so bots need nothing new (§5.1) | Fable |
| `TF-1` and `TF-2` land before `Replay-1` reaches players | lead |
| Stone hardness 120 → 130, with graded carving so under-powered blasts chip it (§3.2) | Neon |
| Metal is created only by the Ultimate `world_brush`, with an 18 px keep-out round enemies, and by `petrify_wave` from existing terrain (§3.3) | Neon |

## 1. What exists

- **Carving is binary.** `explode()` skips a cell when `hardness > power`; `drill()` bores Solid
  and Powder cells with `hardness <= 120` (`DRILL_POWER`, a constant, as is `DRILL_WIDTH` 14).
  `digging_aura` and the saw use the `SOFT` tag, not hardness.
- **Hardness today:** Gunpowder 5, Sand 10, Crystal 30, Wood 40, BouncyShroom 40, Stone 120,
  Metal 200, Bedrock 255 (indestructible).
- **Blasts** run through the effect queue: 16 effects a tick, first in first out, radius capped
  at 64 px. One r 64 blast touches about 12 900 cells.
- **Filling:** `open_for` treats Air and gases as open and refuses a Solid-phase cell inside a
  living Artificer. The swift Painter's Bridge and the Material Brush use it.
- **INV-6** is backed by an unstick: an Artificer overlapping Solid cells rises up to 24 px a
  tick. `cryo` already relies on it when it freezes water round a swimmer.
- **Known defect:** the `drill()` and swift-bridge loops sample a rotated lattice and truncate,
  which leaves cells untouched at oblique angles. Replicating the arithmetic for a 14 × 210
  corridor: none missed at 0°, 169 of 1 856 at 22°, 331 of 1 898 (17 %) at 45°. Measured in a
  script, not in the sim.

## 2. The stamp helper

Every effect in this spec is one **shape** with one **cell rule**:

| Cell rule | Disc | Ring | Corridor | Column | Polyline |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `Fill(mat)` | Boulder | Dome | Bridge, swift bridge | Pillar | Paint |
| `Erase(power)` | Burrow, per step | | Beam, Drill | | |
| `Shatter(power)` | shatter blasts | | Fault | | |
| `Transmute(mat)` | `SB-5`, `petrify_wave` | | | | |

**Shapes** are exact integer tests, so they have no holes: a cell is in a corridor when its
offset from the origin satisfies `0 <= dot <= len` and `|cross| <= half` in Q14. A row scan of the
bounding box is enough; the largest case (36 × 380 at 45°) is about 86 000 tests. `Drill` and the
swift bridge move onto the helper in `TF-1`, which fixes the defect above.

**Cell rules:**

- **`Fill(mat)`**: a Solid or Powder material fills Air, gases and liquids; a liquid fills Air and
  gases only. Nothing else is overwritten, so Bedrock and standing terrain are safe.
  **Guard (INV-6):** a Solid-phase material never fills a cell inside a living Artificer's hitbox
  grown by 2 px (more for a material with a `keep_out`, §3.3). It is tested per cell when the
  cell is written, so it holds for stamps that run over several ticks. Powders and liquids need no guard.
- **`Erase(power)`**: Solid and Powder cells with `hardness <= power` and below 255 become Air.
  Liquids and gases are left to flow in.
- **`Shatter(power)`**: Solid cells with `hardness <= power`, below 255 and with a `rubble`
  material (§3) become Air (30 %) or that rubble (70 %), by the cell's hash. Other cells are
  only woken.
- **`Transmute(mat)`**: as `SB-5`, plus the `Fill` guard when `mat` is Solid.

All randomness is `cell_rng(key, x, y)` with a key from seed, tick and the effect's id, never
iteration order. All writes go through `put`, which wakes the chunk (INV-4).

## 3. Durability

### 3.1 One rule

**A terrain remover has a `power`; it removes a cell only when `hardness <= power`, and a
travelling remover stops at the first cell that is harder.** This already holds for blasts and
the drill. It now holds for Beam and Burrow, so Metal (200) protects against everything below
power 200 and Bedrock (255) against everything.

| Tier | Materials | Removed by |
| :--- | :--- | :--- |
| 0 loose | Sand, Snow, Gunpowder, Brimstone, Ash | anything |
| 1 brittle | Dirt, Crystal, Wood, Ice, BouncyShroom | anything with power 40 or more |
| 2 sturdy | Stone (130) | power 130 or more; blasts from 91 chip it (§3.2) |
| 3 armoured | Metal | power 200 or more (`obliteration_beam`, `tectonic_quake`, `singularity_collapse`), Acid |
| 4 anchor | Bedrock | nothing |

Failure modes stay data: burning (`burn`), melting and quenching (reactions), dissolving (Acid),
and the new **`rubble: Option<Material>`** on a material (a Powder; checked when tables load),
which `Shatter` reads. Neon: Stone, Dirt and Metal → Sand; Ice and Crystal → Snow; Wood and
BouncyShroom → Ash.

New data (Neon): Stone hardness 130; `power` 130 on `tunnel_drill` and `abyssal_drill`; 140 on
`burrow_mole`, `carving_lance` and `crumble_wave`, which therefore cut Stone and stop at Metal;
`meteor` blast power 95 → 160.

### 3.2 Graded carving

Stone at 130 as data alone would be immune to the `bomb` (120) and the mine (100). So blasts
chip:

- For a blast of power `p` and a cell of hardness `h` below 255, the shortfall is `h − p`.
- Shortfall 0 or less: carved as now.
- Shortfall 1 to 39: carved only within `radius × (40 − shortfall) / 40` of the centre, tested
  on squared integers.
- Shortfall 40 or more: untouched.

Bomb against Stone: radius 11 → 8. Mine: 8 → 2. The band (40) is one constant in `flags.ron`.
The rule is stateless and applies to carving and shatter blasts alike. Corridors and Burrow stay
binary (§3.1).

### 3.3 Metal and enclosure

An Artificer walled in Metal with nothing above power 200 in the book cannot get out, so the
ways to make Metal are limited (Neon):

- Metal is **not** a material of the standard `runic_painter` or `bastion_dome`. Their sturdiest
  material is Stone, which every book can chip.
- The Ultimate `world_brush` may paint Metal, with a **keep-out of 18 px** round Artificers of
  other teams. The caster and teammates keep the ordinary 2 px guard, so a caster can still
  armour their own bunker.
- The keep-out is material data, `keep_out: u8` (Metal 18, default 0), read by the `Fill` guard.
  `sim` names no material, and any later rune that fills Metal inherits it.
- `petrify_wave` may turn **existing** terrain into Metal. It never fills Air, and the keep-out
  does not apply to `Transmute`.

**Accepted residual:** a Stone dome dropped on a rival and then petrified to Metal is a
two-cast enclosure. In a duel the rival has a turn in between and Stone is always escapable; a
team can do it without a gap. Neon's ruling keeps this combination.

## 4. Sim primitives (`TF-1`)

New `ModuleStats` fields: `width: u16`, `power: u8`, `impulse: Fx`. `range` is the length, height
or radius of the shape; `width` its width or thickness.

### 4.1 `DeliveryKind::Construct(Bridge | Pillar | Boulder | Dome)`

| Shape | Flight | On arrival |
| :--- | :--- | :--- |
| `Bridge` | instant, as `Drill` | `Fill` corridor `range × width` along the aim, starting clear of the caster; as a payload, along the surface normal |
| `Pillar` | bolt | a column `width × range` **grows** from the impact floor (below) |
| `Boulder` | lob | impact blast for damage and knockback, then a `Fill` disc of radius `range` (`CraterPct`, cap 32) |
| `Dome` | lob | a `Fill` ring, outer radius `range`, `width` thick |

- A stamp made on arrival is an effect in the ordinary queue, so a Boulder's knockback resolves
  before its disc is written. The impact blast is a `blasts.ron` entry with `power: 0`.
- **Dome is a full ring.** On the ground its lower half is already terrain; in mid-air it is a
  bubble. There is no orientation rule.
- **Pillar growth.** The base of each x-column roots down at most 16 px to the first closed cell.
  The column then rises 6 px a tick. An Artificer standing in its footprint is carried on top;
  if a rider meets a ceiling the pillar stops. When growth ends, riders get `impulse` straight
  up. An x-column stops where it meets Solid terrain. Bodies are not carried.

### 4.2 Beam: `Drill` with data

`carving_lance` and `obliteration_beam` are `Drill` modules. `drill()` reads `width` (scaled by
`CraterPct`, cap 36), `power` and `impulse` from stats, pushes every Artificer it damages along
the beam, and leaves Embers in 1 of N Air cells within 2 px of the corridor (N in data, 0 = off).
It stops at the first centre-line cell harder than `power`, as now, and fires its trigger there.
One tick; at most about 13 700 cells.

### 4.3 `Behaviour::Burrow { distance, width, power }`

- Applies to flying bodies (Bolt, Lob, Flask, Mine, Transmute, Pillar, Boulder, Dome). No effect
  on instant deliveries, Brush, Saw or Paint.
- **It postpones the body's terrain impact.** On touching terrain it can enter (`hardness <=
  power`), the body tunnels straight along its entry direction at 4 px a tick, with no gravity,
  wind, homing or boomerang, erasing a disc of diameter `width` each pixel.
- It ends when the next cell was open before the carve (it emerged), on an Artificer, at a cell
  harder than `power`, at the map edge, or when `distance` is spent. Whatever the delivery does on
  terrain impact happens there: a bomb detonates, a flask spills, a Mine sticks and arms, a
  Pillar rises.
- `bouncy` is ignored when the body can enter. A body that burrowed never bounced, so `OnBounce`
  fires once at the end (artificer-spec §14, rule 2).
- `BodyView` gains `burrowing: bool` for the tracking spark. The preview draws the straight
  tunnel with the same pure code.

### 4.4 Shatter

- **Disc: a blast mode.** `BlastProps` gains `shatter: bool`. Such a blast applies `Shatter`
  instead of carving, and keeps the blast's damage, impulse, `CraterPct`, cast numbers, bot radius
  and preview. `crumble_wave` and `tectonic_quake` are Lob modules with shatter blasts.
- **It expands as a wave:** 8 px of radius a tick, by re-queuing itself, at most about 4 400
  cells a tick. Damage and impulse apply once, when it starts. Radius cap 88 for shatter blasts;
  carving blasts keep 64.
- **`DeliveryKind::Fault`:** a bolt; on impact a `Shatter` corridor `range × width` straight down
  from the impact point, its centre line jittered by the row hash, plus an impact blast
  (`power: 0`) for damage and knockback.

### 4.5 Runes that reuse what exists

- **`petrify_wave`** is `Transmute` data (`SB-5`), not `ultimate_only`. It never fills Air.
- **`singularity_collapse`** is a Lob with an innate `Vortex` and a new blast
  (`cataclysm_crater`). There is no stick state: a lingering pull is a timed fuse in the chain,
  as `SB-5` rules.
- **`acid_geyser`** is Brush data (`cells: 240`). A Brush is a straight stream over 42 ticks;
  `speed`, `gravity_pct` and `wind_pct` have no effect on it. An arcing hose would be new sim
  work and is not in this spec.

## 5. Painting (`TF-2`)

### 5.1 Input

```rust
pub enum Act {
    // ... existing variants, order unchanged ...
    /// A painted cast. Accepted only for a slot whose delivery is `Paint`.
    CastStroke { slot: u8, stroke: Stroke },
}

pub struct Stroke {
    pub n: u8,                    // 1..=16 waypoints in use
    pub pts: [(u16, u16); 16],    // map pixels, the `SandboxOp::Paint` convention
}
```

- **Appended last.** Old replay logs then still decode, which the version-mismatch view needs
  (replays-and-inspect-spec §10).
- `Act` and `TickInput` stay `Copy`. About 100 bytes on the wire, once per cast.
- **`Act::Cast` on a Paint slot is legal:** it paints a straight stroke along `aim`, `power`
  percent of the shorter of ink and reach. Bots, keyboards and agents need nothing new.

### 5.2 Validation

- **Rejected** (`InputRejected`): `n` of 0 or above 16; `CastStroke` on a slot that is not Paint.
- **Never rejected for geometry.** In order: each waypoint is clamped to the map, then radially
  to `range` from the caster's centre; the path is walked cell by cell and cut where the ink
  runs out. Ink is counted in half-pixels, 2 for a straight step and 3 for a diagonal, so there
  is no square root.
- One pure function plans the stroke. The sim, the preview and the ink gauge all call it.
- Cooldown and turn flow are those of `Act::Cast`. In Simultaneous the clamp runs at Execute.

### 5.3 The pen

- A stroke is drawn by a **pen body** (`Mode::Pen`) that walks the planned path at the module's
  `speed` (Neon: about 12 px a tick) and applies `Fill` discs of the brush radius. The stroke
  lives in a side table in sim state (hashed and snapshotted), freed when the pen ends.
- Sim caps: 16 waypoints, brush radius 16 (`CraterPct`), ink 600 px (`CellsPct`), 32 live
  strokes. Copies beyond the table are dropped.
- The trigger fires at the end point, along the last segment; a timed fuse waits there as it
  does for a Brush.

### 5.4 Modifiers

| Modifier | On Paint |
| :--- | :--- |
| `triple_cast`, `twin_fork`, `starburst_ring` | copies are the stroke rotated about the caster by the fan angles |
| `phase_step` | adds its distance to `range` |
| `cryo` | acts at the end point only, not along the stroke |
| `cataclysm_charge` | brush radius through `CraterPct` |
| flight modifiers (`bouncy`, `homing_drift`, `burrow_mole`, gravity) | no effect |

### 5.5 Client, modes and agents

- Desktop drag and touch drawing, the reach ring and the ink gauge are client work (Neon's UX).
- Turn-Based: the stroke is the Action cast. Simultaneous: planned, then drawn at Execute. Live
  Trial: cast on release.
- Agents: an optional `cast_stroke` action with a point list; `OBS_VERSION` bumps.

## 6. Runes and starter book (Neon; numbers are tuning)

Indices are positions in `modules.ron`, so the two Paint runes come last and `TF-1` leaves no gap
(Neon's messages number the last four painter 50, dome 51, petrify 52, brush 53).

| Idx | Id | Kind | Pts | Ult | Key numbers |
| :--- | :--- | :--- | :---: | :---: | :--- |
| 38 | `runic_bridge` | `Construct(Bridge)` | 2 | | 96 × 8 |
| 39 | `earth_pillar` | `Construct(Pillar)` | 3 | | 18 × 76, impulse 7.5 |
| 40 | `boulder_drop` | `Construct(Boulder)` | 3 | | r 18, damage 20, impulse 5.0 |
| 41 | `worldforge_monolith` | `Construct(Pillar)` | 4 | yes | 34 × 150, damage 28, impulse 11.0 |
| 42 | `burrow_mole` | `Burrow` modifier | 2 | | distance 130, width 10, power 140 |
| 43 | `carving_lance` | `Drill` | 3 | | 14 × 210, power 140, damage 22 |
| 44 | `acid_geyser` | `Brush` | 3 | | 240 cells |
| 45 | `obliteration_beam` | `Drill` | 5 | yes | 28 × 380, power 220, damage 42 |
| 46 | `crumble_wave` | Lob, shatter blast | 3 | | r 34, power 140, damage 16 |
| 47 | `fault_cleaver` | `Fault` | 3 | | 140 × 14, power 160, damage 18 |
| 48 | `tectonic_quake` | Lob, shatter blast | 5 | yes | r 64, power 220, damage 34 |
| 49 | `singularity_collapse` | Lob, `Vortex`, blast | 5 | yes | blast r 26, power 220, damage 36 |
| 50 | `bastion_dome` | `Construct(Dome)` | 3 | | r 34, 9 thick |
| 51 | `petrify_wave` | `Transmute` | 2 | | r 24 |
| 52 | `runic_painter` | `Paint` | 3 | | reach 150, ink 160, brush r 5 |
| 53 | `world_brush` | `Paint` | 5 | yes | reach 340, ink 440, brush r 11 |

Material lists per rune are Neon's and live in `modules.ron`, with the §3.3 limits: no Metal on
`runic_painter` or `bastion_dome`; Metal on `world_brush` and `petrify_wave`. `tunnel_drill` and
`abyssal_drill` take `power: 130`.

**`Geoclast`** (`content/spellbooks/geoclast.ron`, Swift `gust_wave`), a fourth starter, ships
with `TF-2`: `runic_painter[Stone]` (3), `bastion_dome[Stone]` (3), `earth_pillar[BouncyShroom]`
(3), `burrow_mole` + `crumble_wave` (5), `carving_lance` + `on_impact` + `petrify_wave[Metal]`
(7), standard total 21 of 35; Ultimates `cataclysm_charge` + `world_brush[Metal]` (9) and
`obliteration_beam` + `on_impact` + `tectonic_quake` (12). Three standard spells have cooldown 0,
so INV-12 holds.

## 7. Bounds

| Effect | Cells | Spread |
| :--- | :--- | :--- |
| r 64 carving blast (reference; 16 a tick allowed) | 12 900 | one tick |
| `worldforge_monolith` | 5 100 | 25 ticks |
| `obliteration_beam` (36 wide at cap) | 10 600 (13 700) | one tick |
| `tectonic_quake` r 64 (r 88) | 12 900 (24 300) | 8 (11) ticks |
| `world_brush` (30 wide) | 9 700 (13 200) | 37 ticks |
| `burrow_mole` | 1 300 a body | 33 ticks |

- **The stamps are cheap; the aftermath is the risk.** These spells wake large regions every
  turn, and an all-awake tick already measured 18 ms p99 on wasm on the S map, against a 6 ms
  limit. **Gate:** a perf scenario in the INV-10 corpus with a cataclysm `tectonic_quake` and a
  Sand `world_brush` on a solid L map, native and wasm. If it fails, the caps come down; they
  are data plus the sim caps above.
- INV-8 gains: live strokes ≤ 32. Bodies stay ≤ 256.

## 8. Events

One new event, raised once when a stamp starts, for the client's effects:
`SimEvent::Stamp { kind, at, to, size, mat }` (`to` is the far end of a corridor or column).
Module-specific looks are chosen by module id from the `Cast` event.

## 9. Units, versions and tests

| Unit | Content | Versions | Rough size |
| :--- | :--- | :--- | :--- |
| **`TF-1`** | stamp helper, Drill and swift bridge moved onto it; Construct; Drill stats; Burrow; shatter blasts; Fault; `rubble`, `keep_out` and graded carving; runes 38..=51 | `SIM_VERSION` +1 | 3 weeks |
| **`TF-2`** | `Act::CastStroke`, stroke planning, pen body, runes 52..=53, drawing on desktop and touch, agent action, `Geoclast` | `SIM_VERSION` +1, `PROTO_VERSION` +1, `OBS_VERSION` +1 | 2–3 weeks |

- Numbers are assigned when each unit lands, on top of `Juice-2` (`SB-4`, `SB-5`). The lives
  track's planned numbers (lives-spec) move accordingly; the PM renumbers.
- The spellbook format does not change: module indices are checked against the tables.
- Both units change `sim_id`, so they land before `Replay-1` reaches players (lead).

**Tests (done when these run):**

- Every shape at 16 angles: no cell inside the shape is missed (the §1 defect).
- INV-6 fuzz: random `Fill` stamps of every shape round standing, falling and swimming
  Artificers; no overlap with Solid cells beyond the invariant.
- Durability: each remover against each tier; a Metal wall stops `carving_lance` and
  `burrow_mole`, and `obliteration_beam` cuts it. Graded carving: bomb and mine crater radii in
  Stone; nothing at a shortfall of 40.
- Keep-out: a Metal fill leaves 18 px round a rival and 2 px round the caster.
- Pillar: a rider is carried and launched; a ceiling stops the pillar.
- Burrow: emerges, exhausts, stops at Metal and Bedrock; a burrowed Mine arms; `OnBounce` fires
  once.
- Stroke: fuzz of arbitrary `CastStroke` inputs never panics (INV-9); the plan function equals
  what the pen draws; ink and reach clamps; `Act::Cast` on a Paint slot.
- Golden replays regenerated; the determinism gate (INV-2) on a corpus that uses every new rune.
- The §7 perf scenario.

## 10. Unverified

- Tick time after large shatters and paints, on any target (§7).
- The hole counts in §1 come from a script that mirrors the loop, not from the sim.
- Whether `compile` reads `behaviours` on a Delivery module (needed for the innate `Vortex`).
- Memory cost of the larger `TickInput` wherever inputs are buffered unencoded.
- The existing failure-mode reactions (burn, melt, dissolve) were not re-checked one by one.
- All sizes are rough estimates.
