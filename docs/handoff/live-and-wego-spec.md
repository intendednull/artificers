# Live Trial and Simultaneous (WeGo): contract spec

Author: Fable (technical designer, `b08eb958`), 2026-12-12, with Neon's (`ae3cb452`) pacing,
numbers and UX. Status: **approved by the operator, nothing built.** Three play modes will exist:
Turn-Based (today), **Live Trial** (real time, no turns) and **Simultaneous** (everyone plans at
once, then all plans play together).

The [shared recovery curve](../spell-cooldowns.md) supersedes the original
spell timers and opening locks in §2.2 for SIM 31. Every workshop spell starts
ready. Swift and global recovery retain their separate timers.

## 0. Decisions

| Decision | By |
| :--- | :--- |
| Live Trial is approved with **no separate spike gate**. Benchmarks are part of the build; where phones, large player counts or L maps struggle, the game shows guidance instead of blocking | operator |
| Live netcode is **input-delay lockstep timed by the sequencer, with no rollback** | Fable, lead |
| LLM seats are Turn-Based and Simultaneous only; not Live Trial in the first version | operator |
| Simultaneous is its own third mode | operator |
| Simultaneous plans are **sealed at the sequencer**; P2P rooms show a host-trust caveat; no commit-then-reveal in the first version | lead |
| In two-seat Squad a seat plans one Artificer per round; a lock is final; colliding respawns resolve by placing in seat order | Neon |
| Order: `SB` and `Prof-1` → Lives, Live Trial, replays and inspect together → Simultaneous → `Prof-2` and the Gallery | operator |

Both modes reuse, unchanged: the grid and automaton rules, materials, reactions, 5+2 spellbooks,
physics, renderer, audio, profiles, sharing. Neither touches a stored format. Both depend on the
Lives track (`docs/handoff/lives-spec.md`) for `Act::Respawn`, placement and cast numbers.

Lobby: `select.lobby.play_style` = `Turn-Based | Live Trial | Simultaneous` (Neon).

## 1. Shared sim change: the multi-seat tick

```rust
impl Sim {
    /// One input per seat, index = seat. Applied in a seat order that rotates (by round in
    /// Simultaneous, every 60 ticks in Live Trial) so no seat is always first.
    pub fn tick_multi(&mut self, inputs: &[TickInput], out: &mut Vec<SimEvent>);
}
pub enum Needs { /* … */ All, Plans }   // All: every seat's input for the next tick (Live);
                                        // Plans: every seat's plan for the next round (Simultaneous)
```

Turn-Based keeps `tick` and its turn machine bit for bit; the existing replay corpus proves it.
Each mode has its own match machine beside the turn machine. `SIM_VERSION` is bumped by each
unit that lands sim behaviour.

## 2. Live Trial

### 2.1 Netcode

```rust
// client → sequencer, every 2 ticks
LiveInput { seat: SeatId, frames: Frames }           // the inputs sampled since the last message
LiveHash  { tick: u32, hash: u64 }                    // every 120 ticks
// canonical log
LogEntry::Bundle { first_tick: u32, inputs: Vec<Frames> }   // one Frames per seat, BUNDLE_TICKS each
```

- **The sequencer owns the clock.** `RoomCore` runs a 60 Hz tick counter from match start and
  closes a bundle every `BUNDLE_TICKS = 2`. It takes each seat's queued inputs in order. It never
  waits for anyone and never simulates.
- **A seat with nothing queued** repeats its last held buttons and aim with no action for at most
  15 ticks, then gets neutral input. Its Artificer stands still; the existing grace and
  `SeatLeft` rules then apply. A seat's queue is capped at 30 ticks; on overflow the oldest ticks
  that carry no action are dropped first, so a cast is never silently lost.
- **Clients simulate only logged bundles.** There is no speculation and no rollback. A client
  keeps a jitter buffer of 2–6 ticks (adaptive) and, when behind, runs up to 4 ticks a frame. A
  client more than 10 s behind shows a "catching up" notice; nobody else is affected.
- **Felt delay** is about the round trip to the sequencer plus 33 ms of batching plus the buffer.
  Aim stays instant because it is client UI. Guidance thresholds: round trip ≤ 60 ms good, ≤ 120 ms
  playable, above 150 ms warn.
- **P2P:** the host is the sequencer. It delays its own inputs by the median delay of the other
  players so it has no advantage.
- **Reconnect** replays the log, as today. A long match means seconds of catching up on desktop
  and longer on a phone.
- A `PROTO_VERSION` bump. The relay's cost is one small timer per room; egress is about 8 KB/s per
  client at 32 players before run-length savings.

### 2.2 Sim rules (Neon's numbers, in ticks at 60 Hz)

| Rule | Value |
| :--- | :--- |
| Global recovery after any cast | 36 |
| Standard spell cooldowns for turn-cooldown 0 / 1 / 2 / 3 | 72 / 240 / 420 / 660 |
| A standard spell with turn-cooldown 3 starts the match at | 360 |
| Ultimate cooldowns for turn-cooldown 3 / 4 / 5 | 900 / 1200 / 1500; all start at 900 |
| Swift cooldowns for turn-cooldown 1 / 2 | 300 / 480 |
| Hover | recharges after 24 ticks off hover: 65 a second grounded, 20 a second airborne |
| Status damage | every 120 ticks; the contact damage cap of 20 applies per 120-tick window |
| Sudden death | at 90 / 120 / 150 s on S / M / L; the tide rises 8 / 12 / 16 px every 180 ticks after a 30-tick warning |
| Knockout with a life left | down 120 ticks, then up to 480 to pick, then 120 of invulnerability that ends on a cast |
| Format | Last team standing, with the terminal Lava Tide rule below. Typical matches run about 2.5–4.5 minutes with 4 lives. |

If the final row of Lava Tide fills and multiple teams remain in play, the timer shows 12 seconds of final play. This covers a full 10-second placement window and a two-second shield for a knockout on that last rise. Lava still flows and players can act normally. The rise warnings stop because the lava level cannot move any higher. A last surviving team wins immediately. At zero the highest total remaining team lives wins, then total standing HP, then a draw. Count a downed player's remaining lives and exclude departed seats. This rule is specific to Live Trial with Lava Tide enabled. Turn-Based and the Lab keep their clocks.

- A spellbook is the same in every mode; the mode maps its turn-cooldowns to ticks.
- Deaths and the win check resolve immediately. There is no retreat, no pass and no settle phase.
- **Cast input** (Neon): on desktop a click casts at once, with power from the cursor's distance
  to the Artificer (20 % at the feet, 100 % at 180 px or more). It is the same
  `Act::Cast { slot, power }`, so `TickInput` does not change.

### 2.3 Performance rules

Live play never lets the world settle, so the automaton is the limit, not the netcode.

- **Cell budget.** In Live Trial the automaton scans at most `LIVE_CELL_BUDGET` awake cells a
  tick; the remaining awake regions keep their place in a fixed rotation and run on later ticks.
  The budget counts cells, not time, so it is deterministic. Under overload distant sand falls in
  slow motion; frames do not drop and devices do not fall behind. Turn-Based and Simultaneous have
  no budget, so their behaviour and goldens do not change.
- **Projectile share.** The sim allows 256 live projectiles and props. In Live Trial and
  Simultaneous each seat may own at most `max(16, 256 / seats)` of them; a cast beyond that is
  rejected with a new `RejectReason`. One player cannot starve the rest.
- **Measurements are a deliverable of the first Live unit**, not a gate: tick cost under
  continuous casting on S, M and L, native and wasm, for 2, 4, 8 and 16 seats, and a scripted phone run,
  each with `rustc --version`. `LIVE_CELL_BUDGET` and the guidance thresholds (which devices and
  map sizes get a warning) are set from them.
- Known today (S, desktop wasm, measured): a quiet tick 0.12 ms; a flood scene 4.0 ms mean,
  18 ms at p99. The Live Trial builder owns emulated Android Chrome. The client lead owns
  [device timing](../playtest/coverage-map.md#measurement-owners).

### 2.4 Bots, LLM seats, hashes

- **Bots:** a new reactive controller. It decides a few times a second with a handful of shot
  previews per decision (approach, take cover, fire the best ready spell, dodge). It never clones
  the sim. It runs on the owner's client and sends input like a player.
- **LLM seats** are refused in a Live Trial room. A later option is an LLM issuing intents that
  the reactive bot executes.
- **Hashes:** every client reports a state hash every 120 ticks; a mismatch is handled as a
  desync is today.

### 2.5 Units

| Unit | Content | Rough size |
| :--- | :--- | :--- |
| **Live-1** sim | `tick_multi`, the live match machine, §2.2 rules, cell budget, projectile share, the measurements | 2–3 weeks |
| **Live-2** proto + room | sequencer clock, bundles, live driver, hashes, reconnect, relay and P2P | 2 weeks |
| **Live-3** ui + client | input sampling, jitter buffer, camera on the local Artificer, HUD, touch controls | 2 weeks |
| **Live-4** agent + harness | reactive bot, headless live matches, QA rubrics | 1.5 weeks |

## 3. Simultaneous (WeGo)

### 3.1 Round

`TurnIntro` → **`Execute`** (`PhaseTicks.execute` = 240 ticks, every seat's plan at once) →
`Chaos` (the existing quiescence rule; cap 480 ticks) → `TurnResolve`. One round per cycle.

- **Planning is not sim time.** Between rounds the sim does not tick and `needs()` is
  `Needs::Plans`. The world is frozen and identical on every peer, so a local copy stays valid
  for the whole planning window.
- **A plan is an input slice:** at most 240 `TickInput`s, run-length encoded. While executing
  it the sim applies the usual rules (one cast, one Swift, cooldowns) and rejects anything
  illegal harmlessly. A missing or short plan is neutral input.
- **One Artificer per seat per round**, by the Turn-Based rotation.
- **Cooldowns, wind, hover refill, status ticks and sudden death are Turn-Based's**, counted in
  rounds: standard 0/1/2/3, Ultimates 3/4/5, the opening lockout, sudden death at round 8/9/10/12.
- **Respawn:** a down Artificer's plan starts with `Act::Respawn`. At tick 0 of `Execute` all
  respawning Artificers are placed first, one at a time in that round's seat order, each through
  `respawn_snap` with the enemy gap measured against those already placed; if the snap finds
  nothing, the fallback candidate. Two secret picks that collide are therefore separated with no
  special rule, and a respawn cannot fail.

### 3.2 Protocol and room

```rust
// client → sequencer
Plan      { seat: SeatId, round: u16, frames: Frames }   // ≤ 240 ticks; final once sent
RoundSeen { round: u16 }                                  // finished watching the round
// sequencer → client
PlanState { round: u16, deadline_ms: u64, locked: Vec<SeatId> }   // who has locked, never what
// canonical log
LogEntry::Round { round: u16, plans: Vec<Frames> }        // one per seat; empty = neutral
```

- `RoomCore` keeps plans sealed and logs one `Round` entry when every seat in play has locked or
  the deadline passes. It checks size, owner and round, and never interprets inputs.
- The plan timer (lobby: 10 / 12 / 15 / 20 s, default 12) starts when every seat has sent
  `RoundSeen`, or after the longest possible playback plus 5 s. With an LLM seat present the
  window is the larger of the timer and the LLM think allowance.
- The driver waits for `Round`, runs 240 multi-seat ticks, then free-runs to the next
  `Needs::Plans`. There is no speculation. One state hash per round.
- **Each client plays a round back at its own pace**, so a slow device only delays the next
  planning window. A backgrounded or disconnected player misses a round and rejoins by reading
  the log, which is one small entry per round.
- A plan is typically under 300 bytes and at most about 1.2 KB. A `PROTO_VERSION` bump.

### 3.3 Planning on the client

At plan open the client clones the confirmed sim and runs only the local player's inputs on it,
recording them; everyone else stands still in the preview. `btn.hud.plan.reset` restores the
clone. `btn.hud.plan.lock` sends the recording and is final. On timeout the client sends what it
has recorded.

### 3.4 Hidden information

This is the first mode with secrets. In a relay room the relay holds the plans and reveals them
together. In a P2P room the host's browser is the sequencer, so a modified host could read the
other plans first. The lobby shows, when the room is P2P and the mode is Simultaneous (Neon):

> In P2P Simultaneous mode, the host coordinates plans locally — play P2P only with friends you
> trust, or use a Relay room for sealed plans.

Commit-then-reveal (a hash first, the plan after every hash is in) is the fix if it is ever
needed; it costs one extra round trip.

### 3.5 Bots and LLM seats

- **The Tactical bot is reused.** Its search already assumes a frozen world and one actor. Its
  turn plan is converted to a 240-tick slice, clamped to fit. Easy is unchanged.
- **LLM seats play.** One observation at plan open (`"phase": "plan"`, the slice length, and a
  statement that every enemy acts at the same time), one plan back. The harness holds its own
  clone, so a respawning LLM picks a spot and gets a fresh observation from there with no network
  step. All LLM seats think in parallel, once per round.

### 3.6 Units

| Unit | Content | Rough size |
| :--- | :--- | :--- |
| **WeGo-1** sim | `Execute`, `Needs::Plans`, respawn at tick 0, round rules on `tick_multi` | 1 week |
| **WeGo-2** proto + room | plan messages, sealed store, deadlines, round driver, hashes, reconnect | 1 week |
| **WeGo-3** ui + client | planning clone, record / reset / lock, playback pacing, lobby selector | 1.5 weeks |
| **WeGo-4** agent + harness | bot slice conversion, LLM plan step, observation | 1 week |

Simultaneous needs only `tick_multi` (Live-1) and the Lives track. It does not need Live's
clock, jitter buffer or cell budget.

## 4. Unverified

- Every phone figure, and tick cost under continuous casting on any map size.
- Round-trip times to the relay region from outside the US West coast.
- All sizes are rough estimates.
