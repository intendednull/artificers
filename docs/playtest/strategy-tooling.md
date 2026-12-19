# Playtest strategy tooling (`strategy-ctl.mjs`)

Strategies are small JavaScript modules that turn an observation into a plan. They exist to stop
playtesters from passing or idling during turns, and to let agents author, execute, iterate,
compare and share scripts for Artificers playtests without changing bots or UX.

This is **not a rigid DSL**: a strategy receives the full observation object (or the parsed
browser `ui.md` context) and can use any helpers it likes, or none. Everything is Node stdlib
only (no npm dependencies, no hosted service).

Files:

| File | Purpose |
| :--- | :--- |
| `scripts/playtest/strategy-kit.mjs` | Optional helper library: geometry/aim, gravity+wind lob estimate, nearest foe, ready-slot pick, plan builders, preview parser, terrain/cover helpers, browser `ui.md` parser and seat-ctl op builders. |
| `scripts/playtest/strategy-ctl.mjs` | CLI: `run`, `browser`, `bench`, `list`, `init`. |
| `scripts/playtest/strategies/*.mjs` | Versioned strategies (samples: `example-aimed`, `example-aggressive`, `example-defensive`). |
| `target/playtest/` | Git-ignored scratch output (matches, logs, bench runs). |

## Authoring a strategy

A strategy is an ESM module. Metadata is optional; the entry point can be a default export,
`plan`, or `decide`, and may be async.

```js
import {
  nearestFoe, readySpells, estimateShot, liftedAim, castStep, makePlan, endTurnStep,
} from '../strategy-kit.mjs';

export const meta = {
  name: 'my-strategy',
  description: 'What it does and when to use it.',
  author: 'playtester',
  notes: 'Assumptions or tuning notes.',
};

export default async function plan(obs, ctx) {
  if (!obs?.your_turn) return makePlan(endTurnStep());
  const me = obs.artificers.find((a) => a.you);
  const foe = nearestFoe(obs);
  const ready = readySpells(obs);
  if (!ready.length || !foe) return makePlan(endTurnStep());
  const spell = ready[0];
  const est = estimateShot(obs, spell, foe.pos, { from: me?.pos });
  const aim = est ? est.aim_deg : liftedAim(foe.bearing_deg ?? 0, 20);
  const power = est ? est.power : 0.7;
  const p = makePlan(castStep(spell.slot, aim, power, 'flee'));
  if (ctx?.preview) {
    const preview = await ctx.preview(p, { ticks: 180 });
    if (!preview.selfBlast && !preview.cannot) return p;
  }
  return p;
}
```

The return value is a normal TurnPlan JSON value: an object `{"steps":[...]}`, a bare step
array, or a JSON string. Any extra top-level keys on a returned plan object are ignored; step
shapes are exactly the CLI's (`walk`, `hover`, `move_to`, `wait`, `swift`, `cast`, `cast_stroke`,
`end_turn` — see `docs/playtest/rules-primer.md` and `docs/playtest/llm-playtest.md`).

`ctx` in CLI `run` mode provides:

- `ctx.preview(plan, { ticks })` — runs `artificers-cli match preview --plan-file` and returns a
  parsed object (`raw`, `selfBlast`, `cannot`, `impact`, `closest`, `warnings`, `safe`, ...).
  Default ticks is 180 (3 s) for lob/self-blast checks; pass `{ ticks: 36 }` for the HUD 0.6 s.
- `ctx.cli(args, { timeout })` — runs another `artificers-cli` command (e.g. `match status DIR`)
  and returns `{ code, stdout, stderr }`.
- `ctx.attempt` (1-based), `ctx.rejections` (array of `{attempt, reason, plan}` from rejected
  attempts this turn), `ctx.lastRejection` (the latest rejection text).
- `ctx.matchDir`, `ctx.seat`, `ctx.strategyPath`, `ctx.strategyName`, `ctx.meta`.
- `ctx.fallbackPlan()` — builds the built-in safe fallback plan for the current observation.

Helpers in `strategy-kit.mjs` are all optional. Useful ones: `bearingDeg`, `liftedAim`,
`estimateShot`/`lobEstimate` (free-flight estimate using `obs.wind`, `obs.gravity`,
`obs.g_px_per_tick2` and the spell's `speed`/`gravity_pct`/`wind_pct`), `simulateShot`,
`heuristicSelfBlast`, `parsePreview`, `nearestFoe`, `readySpells`, `pickReadySlot`,
`pickHighGround`, `pickCoverPoint`, `hazardsNear`, `castStep`, `moveToStep`, `walkStep`,
`hoverStep`, `swiftStep`, `endTurnStep`, `makePlan`.

Scaffold and list strategies:

```sh
node scripts/playtest/strategy-ctl.mjs init my-strategy
node scripts/playtest/strategy-ctl.mjs list
node scripts/playtest/strategy-ctl.mjs list --json
```

`init` writes `scripts/playtest/strategies/my-strategy.mjs` and refuses to overwrite without
`--force`.

## Running against a CLI match

Build the harness once and put it on `PATH` (see `docs/playtest/llm-playtest.md`):

```sh
nix develop .#headless -c cargo build -j 4 -p harness --release
export PATH="$PWD/target/release:$PATH"

artificers-cli match new target/playtest/aimed \
  --map drowned_apothecary --seed 7 --seats llm,bot:easy

node scripts/playtest/strategy-ctl.mjs run example-aimed \
  --match target/playtest/aimed --seat 1 --detail standard --max-turns 120 --fallback

artificers-cli match summarize target/playtest/aimed
```

`run` loops: `match observe` → strategy `plan(observation, ctx)` → optional `ctx.preview` →
`match act --plan-file`. A strategy name is resolved in
`scripts/playtest/strategies/`; a path is used as-is. If the match has one `llm` seat, `--seat`
defaults to it; with two `llm` seats pass `--seat N`.

**Never idling.** When a plan is `REJECTED` (or the strategy throws/returns an invalid plan),
`run` re-observes and calls the strategy again with `ctx.rejections` / `ctx.lastRejection` /
`ctx.attempt`, up to `--retries` (default 2 retries, 3 attempts total). If attempts are
exhausted, `--fallback` (on by default; disable with `--no-fallback`) applies a safe fallback:
first ready spell aimed at the nearest foe (lob estimate, preview-checked for self-blast), or
`end_turn` only when no spell is ready. If every ready cast previews as self-blast, the fallback
casts with `allow_self_blast: true` rather than silently passing. A strategy that explicitly
returns `end_turn` is honored. `run` exits nonzero only on unrecoverable errors (missing CLI,
bad strategy, observe failure, timeout, failed fallback).

Every turn is appended to `DIR/strategy-run.jsonl`: `turn`, `round`, `seat`, `strategy`,
observation summary (`ready_slots`, nearest foe, HP, wind/gravity, ...), every attempt (`plan`,
`preview`, `act_output`, `act_code`, `rejected`, `duration_ms`), final `plan`, `preview`,
`act_output`, `timing_ms`, `fallback`, `rejected`, `accepted`, `outcome`, `error`. The match's
normal `transcript.md`, `meta.json` and `artificers-cli match summarize` remain authoritative.

## Browser seats (`seat-ctl.mjs`)

`browser` drives a real browser/CDP seat through `seat-ctl.mjs read` and a **single batched**
`seat-ctl.mjs do` call per turn:

```sh
node scripts/playtest/strategy-ctl.mjs browser example-aimed \
  --seat sora --seat-ctl scripts/playtest/seat-ctl.mjs --max-turns 40
# one batch only (useful for a smoke check):
node scripts/playtest/strategy-ctl.mjs browser example-aimed --seat sora --once
```

Each loop reads `ui.md`, parses Visible Nodes + `## Arena State (read-only)` + `turn_phase` /
`whose_turn` (tolerantly — missing arena fields still allow node-based strategies), calls the
strategy, and executes the returned ops in one `seat-ctl do <seat> '<op1>' '<op2>' ...` batch.
Batching `wait(my_turn)` + select spell + aim/cast + retreat in one `do` call avoids losing turns
to the timer (the remote command round-trip is the bottleneck).

Strategy hooks for browser mode:

- `export function browser(ctx)` — return a list of seat-ctl ops (raw ops are passed through).
  `ctx` exposes the parsed `ui` (`ctx.arena`, `ctx.nodes`, `ctx.viewport`, `ctx.phase`,
  `ctx.myTurn`, `ctx.screen`, `ctx.modals`, `ctx.events`), a synthetic `ctx.observation` (built
  from Arena State, so geometry helpers work), `ctx.kit`, and convenience builders:
  `ctx.waitTurnOp()`, `ctx.selectSpell(slot)`, `ctx.castDesktop(opts)`,
  `ctx.castTouch(opts)`, `ctx.retreat(opts)`, `ctx.planToOps(plan)`, `ctx.safeOps()`.
- If no `browser` export exists, the adapter calls the module's `plan`/`decide` with the
  synthetic observation and converts the returned TurnPlan into ops via
  `browserPlanToOps` (`move_to`, `walk`, `hover`, `wait`, `cast`, `end_turn`; `swift` and
  `cast_stroke` are skipped with a warning — use a `browser(ctx)` hook for those).
- A strategy returning nothing/erroring, or an empty batch while a ready spell exists, falls
  back to `browserSafeOps`: wait for your Action turn (in the same batch), select a ready spell
  (Arena State, else enabled `btn.hud.spell.<0..6>` nodes), cast at the nearest foe, and retreat.
  It never clicks Pass.

Input assumptions (desktop vs touch is chosen from `viewport: ... (touch: true|false)`):

- Desktop: select spell by clicking `btn.hud.spell.<slot-1>` (or `DigitN` key), `click_at` an
  open-arena point along the aim direction from your artificer, with `hold_ms = power * 1200`
  (1.2 s full charge in `crates/client/src/input.rs`), then hold `KeyA`/`KeyD` (and `Space`
  for hover retreats) after `wait until not_phase: action`.
- Touch: select spell, pull-back slingshot `drag` on open arena (`pull = 16 + power * 104` px,
  opposite the aim direction; 16 px deadzone / 120 px full pull in `pointer.rs`), then hold
  `hold.hud.touch.left|right|hover` pads during retreat.
- Logs go to `target/playtest/strategy-browser.jsonl` (override with `--log`), one JSON line per
  executed batch with the parsed summary, ops, exit code, duration and output tail.

## Comparing strategies with `bench`

```sh
node scripts/playtest/strategy-ctl.mjs bench \
  --strategy aimed=scripts/playtest/strategies/example-aimed.mjs \
  --strategy defensive=scripts/playtest/strategies/example-defensive.mjs \
  --maps drowned_apothecary,gallows_bridges \
  --seeds 1,7 \
  --vs bot:tactical \
  --out target/playtest/bench-round2
```

`bench` creates one match per strategy × map × seed with `artificers-cli match new`, runs
`strategy-ctl run` for each, then runs `match summarize` and `match replay-check` over the
directories. It writes `bench.json`, `summary.md` and a concise `summary.html` under `--out`
(default `target/playtest/bench-<timestamp>`, git-ignored) and prints the Markdown table.

Head-to-head (two LLM strategies):

```sh
node scripts/playtest/strategy-ctl.mjs bench \
  --strategy aimed=example-aimed --strategy defensive=example-defensive \
  --maps drowned_apothecary --seeds 1 --vs llm
```

`--vs` accepts `bot:easy`, `bot:tactical`, `pass`, or `llm` (exactly two `--strategy` entries;
seat 1 plays strategy 1, seat 2 strategy 2, both run concurrently). Other flags: `--books`,
`--hp`, `--max-turns`, `--detail`, `--retries`, `--timeout`, `--turn-wait`, `--fallback` /
`--no-fallback`, `--cli`.

Per run the summary reports strategy, seat, opponent, map, seed, result/winner, outcome
(win/loss/draw/in_progress), turns, accepted plans, rejected attempts, fallback turns,
idle/pass (`end_turn` while a ready spell existed), failed steps, invariant violations, errors,
replay check, and average turn time. Rejected attempts and fallback turns are counted from
`DIR/strategy-run.jsonl`; plans/rejections/failed steps/violations/errors also come from
`meta.json` and `match summarize`. `bench` exits nonzero only if no match could be created/run.

## Sharing strategies across rounds

- Commit strategy files under `scripts/playtest/strategies/` with their `meta` (`name`,
  `description`, `author`, `notes`) so other playtesters and later rounds can find and compare
  them with `list` / `bench`.
- Keep iteration scratch (`target/playtest/...`, `strategy-run.jsonl`,
  `strategy-browser.jsonl`, bench dirs) out of git; `target/` is already ignored.
- No hosted sharing service, network API, or new npm dependency is involved. Share by
  committing the versioned module (and optionally the bench summary) to the repo.
- Strategies use only observation fields and standard `TurnPlan` JSON, so the same module works
  on starter maps, custom maps, preset books and custom books. Geometry helpers degrade
  gracefully when optional fields (map grids, skyline, spell speed) are absent.
- Later, bots can reuse the same logic without changing bots or UX now: a strategy module is
  just `observation -> plan`, and `strategy-kit` helpers are pure functions over the observation
  shape. A bot adapter could call a strategy with the sim's `agent::Observation` serialized to
  the same JSON; no strategy depends on the CLI or browser adapter.

## Quick reference

```sh
node scripts/playtest/strategy-ctl.mjs help
node scripts/playtest/strategy-ctl.mjs list
node scripts/playtest/strategy-ctl.mjs init my-strategy
node scripts/playtest/strategy-ctl.mjs run example-aimed --match target/playtest/m1 --seat 1 --fallback
node scripts/playtest/strategy-ctl.mjs browser example-aimed --seat sora --once
node scripts/playtest/strategy-ctl.mjs bench --strategy a=example-aimed --strategy b=example-defensive --maps drowned_apothecary --seeds 1,7 --vs bot:tactical
```

`target/playtest/` is the git-ignored scratch area for matches, run logs, browser logs and bench
outputs.
