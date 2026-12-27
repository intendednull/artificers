# Lives and pick-anywhere respawn: contract spec

Author: Fable (technical designer, `b08eb958`), 2026-12-12, with Neon's (`ae3cb452`) rules,
numbers and UX. Status: **spec, nothing built.** Track `Lives-1/2/3`, after `SB-0..3`
(`docs/handoff/artificer-spec.md`), with its own `SIM_VERSION` 14, `PROTO_VERSION` 5 and
`OBS_VERSION` 4 (PM decision: not folded into `SB-0`).

## 0. Decisions

Operator (2026-12-12): every player gets **4 lives by default**, configurable in Match Rules, and
a knocked-out player **picks anywhere on the map to respawn**.

| Question | Answer | Whose |
| :--- | :--- | :--- |
| Who owns lives | each **Artificer**. Lobby default 4; 2 when a seat controls two Artificers (two-seat Squad), so a seat still has 4 in total | Fable, Neon |
| When a Turn-Based respawn happens | at the start of that Artificer's own next turn, then a full normal turn | Fable, Neon |
| Cooldowns on respawn | standard spells and Swift reset to 0; **Ultimate cooldowns are kept** | Neon |
| Minimum distance from enemies | 40 px, relaxing to 20 then 8 only when nothing passes | Neon |
| Pick timer | 10 s Turn-Based; 8 s in Live Trial after a 2 s knockout spectacle | Neon |
| Invulnerability | none in Turn-Based; 2 s in Live Trial, ended early by casting | Fable, Neon |
| Sudden death default | scales with lives: 1 → round 8, 2 → round 9, 4 → round 10, 6 → round 12 | Neon |
| Round limit | 30; 40 with 6 lives. At the limit: more team lives wins, then more total HP, else a draw | Neon |
| Feats that count knockouts | every life lost (each `Knockout` or `RingOut`), not only eliminations | Neon |

One input (`Act::Respawn`), one validator and one fallback serve Turn-Based and Live Trial. No
stored format is touched, so `Prof-1` does not depend on this track.

## 1. Contract (`sim`)

```rust
pub struct MatchConfig { /* … */ pub lives: u8 }            // per Artificer, 1..=9; lobby offers 1 / 2 / 4 / 6
pub struct PhaseTicks  { /* … */ pub respawn: u32 }         // default 600 (10 s)
pub enum TurnPhase     { /* … */ Respawn }                  // appended after Sandbox
pub enum Act           { /* … */ Respawn { x: u16, y: u16 } }   // appended; feet position, in cells
pub enum RejectReason  { /* … */ BadRespawn }

// state, per Artificer: lives: u8 (starts at config.lives), down: bool, invuln: u16

SimEvent::Knockout  { artificer: ArtificerId, at: Px, lives_left: u8,    // 0 = eliminated
                      by: Option<SeatId>, cast: Option<u32> }
SimEvent::RingOut   { artificer: ArtificerId, at: Px, lives_left: u8,
                      by: Option<SeatId>, cast: Option<u32> }
SimEvent::Respawned { artificer: ArtificerId, at: Px, fallback: bool }

// cast numbers (§2), same SIM_VERSION bump
SimEvent::Cast      { artificer, slot, aim, power, cast: u32 }
SimEvent::SwiftCast { artificer, utility, cast: u32 }
SimEvent::Explosion { at, radius, by: Option<SeatId>, cast: Option<u32>, chain: bool }
SimEvent::Damage    { /* … */ cast: Option<u32> }

impl Sim {
    /// The placement rule (§3).
    pub fn respawn_ok(&self, artificer: ArtificerId, x: u16, y: u16) -> bool;
    /// The nearest valid point within 16 px of `(x, y)`, if any (§3).
    pub fn respawn_snap(&self, artificer: ArtificerId, x: u16, y: u16) -> Option<(u16, u16)>;
    /// Up to 16 candidate spots, in a fixed order (§3).
    pub fn respawn_spots(&self, artificer: ArtificerId, out: &mut Vec<RespawnSpot>);
}
// the Artificer view gains `lives: u8` and `down: bool`
pub struct RespawnSpot { pub x: u16, pub y: u16, pub enemy_dist: u16, pub sightline: bool }
```

- Coordinates are `u16` cells, like `SandboxOp::SpawnDummy`. A position off the grid has no meaning.
- `lives = 1` is today's game exactly: no respawns, no `Respawn` phase, no pips.
- The lobby's default is 4, or 2 when the mode gives a seat two Artificers. It is a default of
  the lobby UI; the sim only reads `config.lives`.
- `Sandbox` ignores `lives`.

## 2. Rules

**Knockout.** An Artificer at 0 HP, or ringed out, is knocked out where and when it is today (at
`TurnResolve` in Turn-Based). It loses one life at that moment:

- with a life left it is **down**: off the map, not targetable, and still counted as in play for
  turn order and the win check;
- with none left it is **eliminated**, as today.

A seat that leaves or concedes loses all its Artificers whatever their lives. A seat is out when
it has no standing and no down Artificer. The win check is otherwise unchanged.

**Round limit.** When the match reaches `round_limit` undecided, the team with the most lives
remaining (summed over its standing and down Artificers) wins; on equal lives, the team with the
most total HP among standing Artificers; a draw only if both are equal. The lobby sets
`round_limit` to 30, or 40 with 6 lives.

**Turn-Based respawn.** When the turn rotation picks a down Artificer, the turn opens with
`TurnPhase::Respawn`: interactive, that seat's input, at most `PhaseTicks.respawn` ticks. It ends
on a valid `Act::Respawn`, on `Act::EndTurn` (meaning "place me by fallback"), or on the timer.
The turn then continues into `TurnIntro` and `Action` as a normal turn.

- The player picks with current information and acts at once, so a spot cannot be camped.
- Only one seat is ever asked for input (`Needs::Input(seat)`), so `Lockstep`, the relay and the
  P2P host do not change.
- A turn-start knockout (status damage in `TurnIntro`) is a knockout like any other; the
  Artificer respawns on its following turn.

**On respawn:** full HP and hover; stains and statuses cleared; velocity zero; fall height reset;
contact accumulators zero. Standard-slot and Swift cooldowns become 0. **Ultimate cooldowns are
left as they are and keep counting**, so dying is not a way to recharge an Ultimate. The opening
lockout is not re-applied.

**Live Trial.** No phase. After a knockout with a life left, the Artificer is down for 120 ticks;
then its seat's `Act::Respawn` is accepted for 480 ticks, after which the fallback places it.
The page of a player who does nothing at all sends the fallback's place itself 300 ticks after the knockout
([details](live-trial.md#dropped-in-after-five-idle-seconds)).
Other players are not paused. On placement `invuln = 120`: damage is ignored while it counts
down, and casting any spell or Swift sets it to 0.

**Cast numbers** (PM decision: they ride this track's `SIM_VERSION` bump, so the cast log and
replays need no bump of their own). Every accepted `Act::Cast` and `Act::Swift` takes the next
number of a per-match counter that starts at 1. The number is stored and inherited wherever the
owning seat is today: projectiles, queued effects, chain blasts. That is sim state, so it is part
of the state hash.

- `Explosion.chain` is true for a blast queued by another blast (the `chain_blast` flag), so a
  client can count the chain reactions of one cast.
- `Damage.cast` is `None` exactly where `Damage.by` is `None` today (burning terrain with no
  owner, fall damage, the tide).
- Each Artificer remembers the seat and cast of the last attributed damage it took in its current
  life; `Knockout` and `RingOut` report them. `None` means the environment did it.
- With these fields one cast-log line (caster, slot, tick, damage total, chain count, knockouts)
  is a pure function of the event stream, in Turn-Based and in Live Trial, where casts overlap.

**Invariant INV-13.** An Artificer's lives never increase and never exceed `config.lives`. After
`Respawned` the Artificer is standing, inside the grid and not overlapping solid terrain.

**Pacing (Neon).** QA4 duels took 5–7 turns per life, so four lives is roughly 20–28 turns. The
lobby's default sudden-death round follows the table in §0 (still overridable), and the Lava Tide
rises 16 / 24 / 32 px a round on S / M / L. Live Trial's sudden death starts at 90 / 120 / 150 s
and its tide rises in steps of 8 / 12 / 16 px every 180 ticks after a 0.5 s warning: a stepped
tide wakes far less of the automaton than one that moves every tick. In Live Trial the contact
damage cap of 20 applies per 120-tick window, matching the 2 s status tick.
[Final tide heat](live-trial.md#full-tide-regression-sim-35) bypasses that cap and the spawn
shield after the last rise. A player can still pick a landing and spend remaining lives.

## 3. Placement

`(x, y)` is the feet position. `respawn_ok` is pure and bounded (a few hundred cell reads). A
point is valid when all of these hold:

1. `x` in `12..w−12`, `y` in `16..h−20`, and at least 24 px above the tide line while it rises. At full height only this clearance condition is waived.
2. The 12×18 box around the hitbox holds no `Phase::Solid` cell and no cell whose material deals
   contact damage (Lava, Acid, Fire, Ember, Electricity: by property, not by name). Harmless
   liquids and gases are fine. Placement never carves terrain.
3. It is at least `gap` px (Euclidean, integer arithmetic on squared distances) from every
   standing enemy Artificer, and does not overlap any standing Artificer's hitbox.

Footing is not required: mid-air is allowed and hover is full.

**The gap relaxes only when it must.** `gap` is 40. If no point of the candidate scan below passes
at 40, the sim uses 20, then 8. Rules 1 and 2 never relax. The tier in force is a pure function
of the state, so the client's preview and the sim agree.

**Snap.** `Act::Respawn { x, y }` places the Artificer at `respawn_snap(x, y)`: the valid point
nearest to `(x, y)` within 16 px, ties broken by smaller `y` then smaller `x`. If there is none
the input is rejected with `InputRejected(BadRespawn)` and the phase continues. The client then
shows "Not safe there" where the player clicked, for as long as they can still pick (at most 1.5 s). **The sim snaps,
not the client,** so a world that moved between the player's click and the tick cannot turn a good
click into a rejection. The client calls the same function to draw its ghost.

**Candidates and fallback.** `respawn_spots` scans one column every 16 px; in each it takes the
topmost valid point that has solid footing within 40 px below it. At most 16 are returned: those
farthest from the nearest enemy, ordered by that distance then by `x`. The scan is bounded by
the grid (64 columns on a 1024-wide map).

The fallback (timer, forfeit, disconnect, bot error) is the first candidate. If the scan finds
nothing at any gap tier, the Artificer is placed at the top centre of the map regardless.
**A respawn never fails**; on a map that is all lava the lives run out and the match ends.

**More Artificers than authored spawns.** The same scan places initial spawns for seats beyond a
level's authored pedestals (each new one maximising its distance from those already placed), so
existing maps need no re-authoring.

## 4. Protocol (`proto`)

- `Act::Respawn` travels in `TickInput` through the canonical log like any action. There is no
  new message.
- `RoomCore` clamps `lives` to 1..=9 when the config is set, and adds the `Respawn` phase length
  (plus the think allowance for a bot or LLM seat) to the turn deadline. A forfeit during
  `Respawn` feeds `Act::EndTurn`, which places by fallback.
- `PROTO_VERSION` 5, because `MatchConfig` is in the lobby state and in `MatchStart`. Replays and
  goldens are re-recorded. Party sharing (profiles-spec §10.4) therefore takes `PROTO_VERSION` 6.

## 5. Bots, LLM seats, observations (`agent`, `harness`)

- **Bots choose from `respawn_spots` and never clone the sim.** Each candidate carries its
  distance to the nearest enemy and a sightline flag (one straight cell walk per enemy, at most
  300 steps).
  - Easy: a seeded random candidate.
  - Tactical: score by height, a sightline to at least one enemy, enemy distance inside its best
    ready spell's range, and height above the tide; the best score wins, smaller `x` on a tie.
    Its ordinary turn planning then runs from the new position.
- **Observation v4:** each Artificer row gains `lives`. In the `Respawn` phase only, the observation
  carries `"phase": "respawn"` and `"respawn_spots": [{"at": [x, y], "enemy_dist": 140,
  "sightline": true}]`: at most 6 at `brief` (about 90 tokens), 12 at `standard`. Spell rows use
  the short form in that observation, so `brief` stays within 800 tokens; the budget test gains
  this case.
- **Action:** `{"respawn": [x, y]}`. A rejected point returns an error naming the nearest valid
  spot. The seat then gets a fresh observation for `Action` from its new position: two calls in
  that turn, each with its own think allowance. A combined respawn-and-cast plan would aim from a
  place the model has not seen.
- Four lives makes a match about four times longer, so an LLM playtest costs about four times
  the tokens. QA runs set `lives` explicitly.

## 6. UI (Neon; `ui`, `client`)

- `select.lobby.lives` (Label "Lives"; `1 (Classic)`, `2`, `4 (Default)`, `6`), first inside
  Match Rules and in its one-line summary.
- `hud.artificer.<idx>.lives`: hidden when `lives` is 1; otherwise diamond pips in the seat
  colour (filled = remaining including the current life), compacted to `◆×3` on `CompactTouch`
  or with 6 lives.
- **Picker:** the camera goes to the whole-arena overview; the turn banner reads
  `CHOOSE RESPAWN · 9s`. Desktop shows a ghost Artificer at the snapped cursor (cyan "DROP" when
  valid; red with "Blocked", "Hazard" or "Too Close" otherwise) and one click places it. On
  `CompactTouch` the spell dock and move pad hide, a tap or drag positions the beacon, and
  `btn.hud.respawn.confirm` ("Drop Here", 160×48 px) or a double tap places it.
- **Effects:** a 0.35 s teleport beam in the seat colour and a `respawn_beam` sound; the Live
  Trial shield is a cyan rune halo.

## 7. Units

| Unit | Content | Rough size |
| :--- | :--- | :--- |
| **Lives-1** sim + proto | §1–4: config, phase, input, lives, placement, turn order, win check and round-limit tiebreak, cast numbers, invariants, deadline, goldens | 1–1.5 weeks |
| **Lives-2** agent + harness | §5 | 3–4 days |
| **Lives-3** ui + client | §6 and its suites | 1 week |

Order (PM): Mobile → `SB-0..3` → **`Lives-1..3` beside `Prof-1`'s pure half and `Codec-1`** →
`Prof-1` storage → Map Sizes → Live Trial. Live Trial reuses the input, the placement rules and
the fallback, so this track lands first.

**Done when:** `scripts/ci.sh` is green; a headless match in each mode with `lives` 1, 2 and 4
ends with every invariant holding; `lives = 1` reproduces the pre-track behaviour in a replay
recorded with the same inputs; a forfeit and a disconnect during `Respawn` place by fallback
identically on every peer; a crowded map exercises each gap tier; an all-lava map terminates.

## 8. Open

Nothing is open with Neon. The sizes in §7 are rough estimates.
