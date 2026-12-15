# Handoff: E1 agent interface (branch `e1-agent`)

Author: E1 implementer (Opus).

## What exists (`crates/agent`, Bevy-free, no I/O, wasm-safe)
- **`MatchInfo`** (`from_init(&MatchInit)`): config + per-seat team and spellbook, which the
  `Sim` does not expose. Every agent call takes `(&Sim, &MatchInfo)`.
- **`obs::observe(sim, info, seat, Detail, events) -> Observation`** (tech §5.2), serde JSON.
  Facts: turn/round/phase/ticks_left/wind/gravity/sudden death; per wizard `pos` (hitbox centre,
  y down), hp/mana/hover, stains, `status` (A3: stain at or above its threshold), `standing_on`, `walk_room` (you), `below` (first liquid/danger
  or the abyss), `rel {dx, up, dist, bearing_deg}`, `los {clear, blocked_by, at}`, `near`; wands
  (modules, delivery, mana, cd, ready, `overcast_only`, speed/gravity/wind/damage/blast radius);
  swift; hazard regions (per material, 4-px blocks joined 8-way: bbox, cells, nearest wizard).
  `standard` adds `skyline` (64), `map` (8×, 64×36), `local` (2×, 48×32 around you); `full` adds
  `map_fine` (4×, 128×72). Maps: highest `obs_priority` per block, ties by count then lower id;
  wizards are digits; the legend lists only glyphs present.
- **`EventLog`**: sim events → lines (`T8 W2 cast wand 1 at 38.0° power 75%`, `T8 W1 took 12
  Burn`), damage summed per wizard/kind/turn, a status reported once a turn; `since(cursor)` for
  per-seat "since last obs".
- **`action::TurnPlan`** (tech §5.3 / CD §6): `from_json` (object or bare list) → quantised
  integer `Step`s (0.1°, 1 %); `walk`, `hover`, `move_to`, `wait`, `swift`, `cast {wand 1–4,
  aim_deg, power, overcast, retreat}`, `end_turn`. `retreat`: `flee` (alias
  `flee_away_from_shot`), `left`, `right`, `hover_left`, `hover_right`, `stay`, `{to: [x, y]}`.
  `check(sim, info, wizard)` gives specific errors ("wand 3 is on cooldown for 2 more turns",
  overcast rules). `to_json` round-trips.
- **`Controller`**: runs a plan tick by tick into `TickInput`s, reports each step
  (`{step, name, ok, reason, ended_at}`), re-checks casts at emission (never sends one the sim
  would refuse), drops movement when the Action timer is about to expire so a planned cast still
  happens, auto-passes when the plan runs out (`auto_pass = false` for one-step-at-a-time agents),
  and runs the retreat policy through `Retreat`. `move_to` and every retreat policy refuse drops
  > 60 px, the abyss, dangerous materials and a 12 px margin at the map's left/right edges, and
  brake airborne momentum against them (`guarded`: checks past the air-braking distance);
  `walk`/`hover` steps are literal.
- **`aim`**: the sim owns the trajectory (`Sim::preview_shot`, A3). `hud_arc` caps it at 0.6 s
  (the HUD and an LLM's `preview`); `landing`; `ShotParams::of_wand` summarises a wand (first
  delivery's stats, largest blast including payloads) for the observation and the bots.
- **`bot`**: `Bot::plan(sim, info) -> TurnPlan`. Easy: random affordable wand, the previewed shot
  landing nearest the nearest enemy but not within 40 px of itself, ±6° / ±12 % noise. Tactical:
  every affordable wand × 46 angles × 6 powers through `Sim::preview_shot`, heuristic damage
  score; each wand's best shot plus the next best (6) replayed on a cloned sim through the turn's
  end, and a pass replayed as the baseline; casts the best real outcome unless passing is better.
  Both deterministic from the match seed (`sim::rng`). Both flee after casting.
- **`harness::play`** + `artificers-cli run` / `artificers-cli observe`: `local_start → resolve → Sim::new → Lockstep`
  with a local echo sequencer (each batch the client sends becomes the next log entry); after the
  match the log is replayed into a fresh observer and the trail compared (INV-1).

## Contract change
- `sim::trig` public (main ec522b6). Fable ruled the sim owns `preview_shot` (A3, merged); the
  agent's mirror is deleted.

## The seat-0 bug (fixed)
Tactical mirrors had seat 0 passing every turn. Not seat indexing: W1's spawns sit near the left
edge, and the walking retreat's wall hop lifted the wizard over the border wall while nothing
guarded an airborne wizard, so its momentum carried it off the grid. Every Tactical verification
replay therefore ended in a self ring-out and the bot passed; Easy lost real matches the same way.
After A3, two more causes of spurious passes: status damage that happens anyway counted as the
cast's self-harm (now scored against a replayed pass), and the top-4 shortlist was all one wand
(now each wand's best first).

## Measurements (chars/4 proxy, `artificers-cli observe --seed 1 --tick 700`)
brief ~533 tokens (target 800), standard ~1 767 (3 500), full ~4 186 (8 000).

## Tests
- `agent/tests/agent.rs`: the HUD arc is the sim's preview capped at 0.6 s; observations
  byte-identical and within targets on both maps; one-pixel hazards survive downsampling;
  controllers move/hover/wait/cast without rejection; illegal casts reported, not sent; every
  retreat policy from each wizard's spawn on both maps (4 seeds) keeps its wizard on the grid.
- `harness/tests/bots.rs`: Easy vs Tactical 20 seeds per map, Tactical vs Easy 10 per map,
  mirrors, pass seats: every match ends with a result, replays to the same trail, one hash per
  turn, zero rejected inputs, zero failed steps, INV-5/8 every tick (INV-6 logged: sim finding
  below), bot seats with 3+ turns cast; mirrors: both seats cast, per-seat totals within 2×;
  reproducible.

## Open / backlog
1. **Sim findings (A3) — fixed in A4** (`a4-sim-fixes.md`; bot tests fail on INV-6 again): (a) INV-6: a wizard in the lava tide under a lava+water stone crust is
   not lifted out (`drowned_apothecary` seeds 1, 10, 17 Easy vs Tactical, tick ~7442; W2 at
   (228, 265)). (b) Burn stacking: Easy's Napalm Brush at its own feet (Oiled + Fire) dealt
   1 040 Burn in one turn (`artificers-cli run --seed 0 --p1 bot:easy --p2 bot:easy`, before Easy's 40 px
   rule). (c) `StatusApplied` re-fires every tick while a gauge sits at its threshold.
2. Glyphs: Slime `l` vs Ice `i` kept (Fable's note); no LLM runs yet (E2). Wizard digits cap at 9.
3. Tactical does not move before casting (no foothold search). Its first-pass estimate ignores
   trails and the caster's footing; the replays catch them.
4. `aim.solve` / assist levels, rules primer, `sp serve --stdio`, batch runner, transcripts: E2.
5. `artificers-cli run` uses a local echo sequencer, not `RoomCore`; `net::Session` over Loopback (F2) would
   exercise the deadline/forfeit path too.
6. Browser bridge (`window.__artificers_game`) is the client's (D/C track): it can call
   `observe`, `TurnPlan::from_json`, `Controller` directly.
