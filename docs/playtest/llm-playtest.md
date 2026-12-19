# LLM playtest runbook (`artificers-cli match`)

> **Where playtest feedback is filed:** in-game and browser Feedback notes go to the
> private Tigris inbox at `feedback/v1/<submitted_at>-<nonce>.json`; the owner reads them
> with `scripts/feedback-inbox.py`. See [Private playtest feedback](../handoff/feedback.md#quick-reference-where-feedback-is-filed)
> for the exact key, JSON format, code locations and inbox procedure. A playtest report's
> ledger is only a summary; the inbox is the raw record.

Any agent that can run shell commands can play a full match: Claude subagents through Bash,
Gemini (or any model) in a Paseo terminal. No API keys, no browser, no long-lived process: the
match lives in a directory and each command is one short call whose stdout is the whole answer.

## Operator steps

1. Build once (in the worktree):
   `nix develop .#headless -c cargo build -j 4 -p harness --release`
   The binary is `target/release/artificers-cli`; put its directory on `PATH` for the playtester or give
   the absolute path in the briefing (below it is written `artificers-cli`).
2. Create one directory per match, e.g. under `target/playtest/` (git-ignored):
   - LLM vs bot: `artificers-cli match new target/playtest/m1 --map drowned_apothecary --seed 7 --seats llm,bot:tactical`
   - LLM vs LLM: `artificers-cli match new target/playtest/m2 --seed 7 --seats llm,llm`; give each agent
     its seat number (`--seat 1` / `--seat 2`). Each polls `artificers-cli match status DIR` until it is
     their turn. A plan for the wrong seat is rejected.
   - Options: `--map drowned_apothecary|gallows_bridges`, `--books ignis,volta` (per seat,
     `default` for the default book), `--hp N` (default 120; lower for short sessions).
3. Paste the briefing below into the playtester (fill DIR, seat and model name).
4. After the session: `artificers-cli match summarize target/playtest/*` for the QA table (seats, result,
   turns, accepted/rejected plans, failed steps, invariant violations, errors, replay check).
   `artificers-cli match replay-check DIR` re-verifies one match (the log replays to the same hash trail).

## Live relay rooms (`artificers-cli join`, `artificers-cli host`)

The same turn files work in a real online room. `artificers-cli join` is a long-running process that holds
the seat over the relay (WebSocket, lockstep, reconnects) and mirrors the match into DIR. The
playtester keeps using `artificers-cli match observe|preview|act|status DIR` exactly as above.

1. Build with the online feature: `nix develop .#headless -c cargo build -j 4 -p harness
   --features online --release` (the binary is still `target/release/artificers-cli`).
2. A room with an `LLM Harness Slot`:
   - **Browser:** the admin adds "LLM Harness Slot" in the lobby and copies its claim token
     (32 hex digits), the room code, and the relay URL.
   - **Headless:** `artificers-cli host http://127.0.0.1:8080 --dir target/playtest/h1 --bot tactical
     [--map gallows_bridges] [--hp 80] [--llm-think 300]` creates the room on a local or
     Docker relay (plain http only). It takes seat 1 itself with a bot brain, adds the slot, and
     prints `ROOM <code>` and `TOKEN seat 2 <hex>` (also in `h1/room.json`). It starts when
     everyone is ready and plays to the end.
3. Run `artificers-cli join ws://127.0.0.1:8080 --room CODE --token HEX --dir target/playtest/m1 &` and
   leave it running; it exits 0 when the match is over. `--bot easy|tactical` instead plays the
   seat with a bot (automated matches). Without `--token` it takes an ordinary seat with no think
   allowance, which only suits bots. `wss://` URLs work (TLS via the `online` feature).
4. Brief the playtester as usual with DIR = `target/playtest/m1`, adding: "The other seat is
   remote. While it plays, run `artificers-cli match status {DIR} --wait 300`. You have about {N} seconds
   per turn."
5. If `artificers-cli join` dies, start it again with the same command: the token reconnects the seat and
   the whole log is replayed. The room keeps the seat for 10 s after a drop, then the seat
   leaves the match.

Per turn, the room allows the slot `llm_think_s` seconds (default 120, at least 15, at most
600 on the relay). The admin sets it in the lobby, or with `artificers-cli host --llm-think`. It covers
all of observe/preview/act; a lapse forfeits the turn, and `act` then says so.

Extra files in a joined DIR: `join.json` (the process's state and heartbeat: `state`,
`done_turn`, step reports, `final_hash`), `plan.json` (written by `act`, consumed by the
process), `blobs/` (the room's level), `room.json` (`artificers-cli host` only). `artificers-cli match replay-check DIR`
checks the mirrored log against the trail the live client computed; two DIRs of the same room
hold byte-identical `log.jsonl` and `trail.jsonl`.

## Files in a match DIR

`match.json` (setup), `start.json`, `log.jsonl` (the canonical input log), `trail.jsonl` (turn
hashes), `meta.json` (counters, invariant violations, errors), and **`transcript.md`**: every
observation, preview, plan (accepted or rejected) and result, appended automatically. Attach
the DIR to bug reports; `DIR + turn` is a complete repro.

## Briefing (copy-paste)

> You are a playtester for **Artificers**, a turn-based wizard duel in a falling-sand world. You
> play seat **{SEAT}** in the match at `{DIR}` using only shell commands. Model: {MODEL}.
>
> 1. Run `artificers-cli match rules` once and read it.
> 2. Loop until a command prints `MATCH OVER`:
>    - `artificers-cli match observe {DIR} --seat {SEAT}` — the state and your options. If it says "not
>      your turn", run `artificers-cli match status {DIR}` until it is.
>    - Optional: `artificers-cli match preview {DIR} --seat {SEAT} --slot N --aim DEG --power P` to see the
>      first 0.6 s of a shot.
>    - Think aloud in 1–3 sentences: what you see, what you intend and why.
>    - `artificers-cli match act {DIR} --seat {SEAT} --plan '<json>'` — read what happened. If it says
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

Paste `artificers-cli match summarize` output above the findings.

## Strategy tooling (optional)

To avoid passing/idling turns and to compare or share playtest scripts, use the strategy tooling:
`scripts/playtest/strategy-ctl.mjs` (`run`, `browser`, `bench`, `list`, `init`) and the optional
helpers in `scripts/playtest/strategy-kit.mjs`, with versioned sample strategies under
`scripts/playtest/strategies/`. Example:

```sh
node scripts/playtest/strategy-ctl.mjs run example-aimed --match target/playtest/m1 --seat 1 --fallback
node scripts/playtest/strategy-ctl.mjs bench --strategy a=example-aimed --strategy b=example-defensive \
  --maps drowned_apothecary,gallows_bridges --seeds 1,7 --vs bot:tactical
```

See `docs/playtest/strategy-tooling.md` for the module contract, retry/fallback behaviour,
browser-seat adapter and bench outputs (`target/playtest/` is git-ignored scratch).
