# LLM playtest runbook (`sp match`)

Any agent that can run shell commands can play a full match: Claude subagents through Bash,
Gemini (or any model) in a Paseo terminal. No API keys, no browser, no long-lived process: the
match lives in a directory and each command is one short call whose stdout is the whole answer.

## Operator steps

1. Build once (in the worktree):
   `nix develop .#headless -c cargo build -j 4 -p harness --release`
   The binary is `target/release/sp`; put its directory on `PATH` for the playtester or give
   the absolute path in the briefing (below it is written `sp`).
2. Create one directory per match, e.g. under `target/playtest/` (git-ignored):
   - LLM vs bot: `sp match new target/playtest/m1 --map drowned_apothecary --seed 7 --seats llm,bot:tactical`
   - LLM vs LLM: `sp match new target/playtest/m2 --seed 7 --seats llm,llm`; give each agent
     its seat number (`--seat 1` / `--seat 2`). Each polls `sp match status DIR` until it is
     their turn. A plan for the wrong seat is rejected.
   - Options: `--map drowned_apothecary|gallows_bridges`, `--books ignis,volta` (per seat,
     `default` for the default book), `--hp N` (default 120; lower for short sessions).
3. Paste the briefing below into the playtester (fill DIR, seat and model name).
4. After the session: `sp match summarize target/playtest/*` for the QA table (seats, result,
   turns, accepted/rejected plans, failed steps, invariant violations, errors, replay check).
   `sp match replay-check DIR` re-verifies one match (the log replays to the same hash trail).

## Files in a match DIR

`match.json` (setup), `start.json`, `log.jsonl` (the canonical input log), `trail.jsonl` (turn
hashes), `meta.json` (counters, invariant violations, errors), and **`transcript.md`**: every
observation, preview, plan (accepted or rejected) and result, appended automatically. Attach
the DIR to bug reports; `DIR + turn` is a complete repro.

## Briefing (copy-paste)

> You are a playtester for **Brimstroke**, a turn-based wizard duel in a falling-sand world. You
> play seat **{SEAT}** in the match at `{DIR}` using only shell commands. Model: {MODEL}.
>
> 1. Run `sp match rules` once and read it.
> 2. Loop until a command prints `MATCH OVER`:
>    - `sp match observe {DIR} --seat {SEAT}` — the state and your options. If it says "not
>      your turn", run `sp match status {DIR}` until it is.
>    - Optional: `sp match preview {DIR} --seat {SEAT} --wand N --aim DEG --power P` to see the
>      first 0.6 s of a shot.
>    - Think aloud in 1–3 sentences: what you see, what you intend and why.
>    - `sp match act {DIR} --seat {SEAT} --plan '<json>'` — read what happened. If it says
>      REJECTED, nothing was applied: fix the plan and send it again.
> 3. Play to win, but your real job is finding problems. Note anything that is a **bug**
>    (wrong numbers, impossible physics, a crash or ERROR line), a **confusing observation**
>    (you could not tell where things are, what a field means, why something happened), an
>    **unfun moment** (no way to reach the enemy, long dull stretches, unfair damage), or a
>    **softlock** (the game stops asking you, or nothing can progress).
> 4. At the end, report in this format (one block per finding, most severe first):
>
>    ```
>    severity: blocker | major | minor | polish
>    kind: bug | confusing | unfun | softlock
>    repro: DIR {DIR}, turn N (from the observation's "turn")
>    what happened / what you expected:
>    ```
>    Then one line each: result, turns played, plans rejected and why, what was most confusing.

## Findings template (for the QA report)

| # | severity | kind | repro (DIR, turn) | finding | model |
| :--- | :--- | :--- | :--- | :--- | :--- |

Paste `sp match summarize` output above the findings.
