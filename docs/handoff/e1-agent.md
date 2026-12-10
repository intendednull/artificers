# Handoff: E1 agent interface (branch `e1-agent`)

Author: E1 implementer (Opus).

## What exists (`crates/agent`, Bevy-free, no I/O, wasm-safe)
- **`MatchInfo`** (`from_init(&MatchInit)`): config + per-seat team and spellbook, which the
  `Sim` does not expose. Every agent call takes `(&Sim, &MatchInfo)`.
- **`obs::observe(sim, info, seat, Detail, events) -> Observation`** (tech §5.2), serde JSON.
  Facts: turn/round/phase/ticks_left/wind/gravity/sudden death; per wizard `pos` (hitbox centre,
  y down), hp/mana/hover, stains, `standing_on`, `walk_room` (you), `below` (first liquid/danger
  or the abyss), `rel {dx, up, dist, bearing_deg}`, `los {clear, blocked_by, at}`, `near`; wands
  (modules, delivery, mana, cd, ready, `overcast_only`, speed/gravity/wind/damage/blast radius);
  swift; hazard regions (per material, 4-px blocks joined 8-way: bbox, cells, nearest wizard).
  `standard` adds `skyline` (64), `map` (8×, 64×36), `local` (2×, 48×32 around you); `full` adds
  `map_fine` (4×, 128×72). Maps: highest `obs_priority` per block, ties by count then lower id;
  wizards are digits; the legend lists only glyphs present.
- **`EventLog`**: sim events → lines (`T8 W2 cast wand 1 at 38.0° power 75%`, `T8 W1 took 12
  Burn`), damage summed per wizard/kind/turn; `since(cursor)` for per-seat "since last obs".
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
  and runs the retreat policy through `Retreat`. `move_to` and walking retreats refuse drops
  > 60 px, the abyss and dangerous materials; `walk`/`hover` are literal.
- **`aim`**: `preview(..)` integrates a cast exactly as the sim does (mirror of A2's
  `Shot::compile` / `spawn_shot` / `step_bodies`, constants copied); `shot_preview(..)` wraps it in
  Fable's `Sim::preview_shot` contract (`sim::ShotPreview`), so the switch when A3 lands is one call.
- **`bot`**: `Bot::plan(sim, info) -> TurnPlan`. Easy: random affordable wand, the previewed shot
  landing nearest the nearest enemy, ±6° / ±12 % noise. Tactical: every affordable wand × 46
  angles × 6 powers through the preview, heuristic damage score, top 4 replayed on a cloned sim
  through the turn's end; casts the best real outcome, passes if every option nets negative.
  Both deterministic from the match seed (`sim::rng`). Both flee after casting.
- **`harness::play`** + `sp run` / `sp observe`: `local_start → resolve → Sim::new → Lockstep`
  with a local echo sequencer (each batch the client sends becomes the next log entry); after the
  match the log is replayed into a fresh observer and the trail compared (INV-1).

## Contract change
- `sim::trig` public (main ec522b6). Fable ruled the sim owns `preview_shot` (types on main
  bba52ab, method with A3).

## Measurements (chars/4 proxy, `sp observe --seed 1 --tick 700`)
brief ~533 tokens (target 800), standard ~1 767 (3 500), full ~4 186 (8 000).

## Tests
- `agent/tests/agent.rs`: preview equals the sim's body positions tick by tick (>10 000 points,
  4 wands × 16 angles × 3 powers × 2 maps × 3 winds) and ends when the body does; observations
  byte-identical and within targets on both maps; one-pixel hazards survive downsampling;
  controllers move/hover/wait/cast without rejection; illegal casts reported, not sent;
  `shot_preview` contract.
- `harness/tests/bots.rs`: Easy vs Tactical 20 seeds per map, Tactical vs Easy 10 per map,
  mirrors, pass seats: every match ends with a result, replays to the same trail, one hash per
  turn, zero rejected inputs, zero failed steps, INV-5/6/8 every tick; reproducible.

## Open / backlog
1. **Switch to `Sim::preview_shot`** when A3 merges; delete the mirror (`aim::preview`,
   `ShotParams` integration constants). Bots' damage estimate still reads `ShotParams` (damage,
   blast) and ignores A3 payloads; the cloned-sim verification step covers the real outcome.
2. Glyphs: Slime `l` vs Ice `i` kept (Fable's note); not yet seen to confuse anyone (no LLM runs
   yet, E2). Wizard digits cap at 9 (max 6 wizards anyway).
3. `status` (A3 statuses) not in the observation yet; stains are.
4. Tactical does not move before casting (no foothold search); Easy flees towards walls and gets
   rung out by knockback sometimes: fine for an Easy bot, note for tuning.
5. `aim.solve` / assist levels, rules primer, `sp serve --stdio`, batch runner, transcripts: E2.
6. `sp run` uses a local echo sequencer, not `RoomCore`; `net::Session` over Loopback (F2) would
   exercise the deadline/forfeit path too.
7. Browser bridge (`window.__brimstroke_game`) is the client's (D/C track): it can call
   `observe`, `TurnPlan::from_json`, `Controller` directly.
