# Handoff: E2 LLM seats and the playtest CLI (branch `e2-llm-seats`)

Author: E2 implementer (Opus). No contract changes, no new dependencies, no `SIM_VERSION` bump.

## What exists
- **`artificers-cli match`** (`harness::matchdir` state, `harness::matchcmd` CLI): `new`, `rules`,
  `observe`, `preview`, `act`, `status`, `replay-check`, `summarize`. The state lives in a
  match DIR (`match.json`, `start.json`, `log.jsonl` = the canonical lockstep log, `trail.jsonl`,
  `meta.json`, `transcript.md`). Each command rebuilds the sim by replaying the log through
  `proto::Lockstep` (no bot re-planning; ~15 ms in release), runs bots and free-run phases with
  E1's `Controller`/`Bot` under a local echo sequencer (as `artificers-cli run`), stops at the next `llm`
  Action phase or the end, and writes the files atomically. `start.json` must equal a rebuild
  of `match.json` and `SIM_VERSION` must match, or the DIR refuses to load.
- `observe`: E1's observation (facts as one JSON line, maps as text grids) + an options block
  (wands with cost/cooldown/ready, swift, step syntax, a worked example plan + preview command).
  Events shown are those since the seat's last plan. Sizes on Apothecary: brief ≤ 800 tokens
  (tested), standard ~1.9k, full well under 8k.
- `preview`: `agent::aim::hud_arc` (the 0.6 s human arc): path samples, impact, closest
  approach to each enemy.
- `act`: `TurnPlan::from_json` + `check` (wrong seat, missing `--seat` with two llm seats,
  malformed/illegal plans → REJECTED, exit 1, only `meta.rejected` and the transcript change);
  else runs the turn and prints step reports, every event line since (≤ 40), HP and position
  of each wizard, and whose turn is next. Panics/stalls are recorded in `meta.errors` and the
  log is left as it was.
- Invariants: `Sim::check_actors` every tick driven; violations go to `meta.json`.
- Docs: `docs/playtest/rules-primer.md` (also `artificers-cli match rules`, compiled in),
  `docs/playtest/llm-playtest.md` (runbook, briefing, findings template).

## Tests (`harness/tests/match_cli.rs`, through the `artificers-cli` binary)
Scripted LLM (fixed plans, falls back on rejection) plays full matches vs `bot:easy` on both
maps to `MATCH OVER`, replay-check and summarize pass; wrong-seat / no-seat / bad JSON / empty /
cast-not-last / off-map / bad wand are rejected with the match files byte-identical, then both
llm seats alternate; same plans → identical log and trail; brief/standard/full within E1
targets; usage errors exit 2.

## Dogfood (drowned_apothecary seed 21, me vs `bot:easy`)
Won in 34 turns (17 plans, 0 rejected); `docs/playtest/dogfood/e2-dogfood-1-transcript.md`.
Fixed: `act` now prints where every wizard ended up (step reports showed a mid-hover position;
I had fallen back into the trench), `--aim=-3` style flags, failed-step counter.

## Backlog / findings
1. **Map (Neon):** on drowned_apothecary the duel spawns have no line to each other: metal
   pillars reach from the ceiling to the wood floors, and posts guard the central block, so the
   only openings are an ~8 px corridor at y 136–144 by the pillars. In the dogfood nobody hit
   anybody in 34 turns; Easy lost by burning itself out.
2. **Default book wand 1** (`material_trail[Fire] + spark_bolt`) sets its own caster Burning
   (−4 then −10 next turn) when cast standing still; both seats did it. Design or bug: Neon/A.
3. **Controller (E1/agent):** a `move_to` that fails (fell into the water trench; hover fuel
   exhausted) still fires the queued cast from wherever the wizard ended. Mine hit the wall
   point-blank (−15). Consider a `cast` flag `"only_if_moved": true` or a self-blast guard.
   `hover` reports `ok` with zero displacement when boxed in.
4. `preview` shows 0.6 s only (human parity, by design); long lobs are blind. If QA finds
   LLMs can't aim, an assist level is a design call (Neon/Fable).
5. Duels only (`--seats` needs 2). No lock file: two agents acting at the same instant on one
   DIR could race (turn order makes it unlikely; the loser's write is lost, not corrupted).
6. A wizard KO'd during the other seat's turn is resolved at that turn's end, so the live seat
   is asked for one more plan with the enemy at 0 HP (`knocked_out: true`). Correct per CD §1.3,
   slightly confusing; the act output could say "W2 is down; the match ends after this turn".
