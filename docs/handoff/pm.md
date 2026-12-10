# PM handoff (Opus PM `a9608c84-a1f1-4d9a-87c8-5d72e97a30c1`), written 2026-12-10 before Integration 1

For a successor PM. Read `AGENTS.md`, `docs/status.md` (roster + backlog, the live board) and the
unit handoffs in `docs/handoff/` first. Lead: `1bfbada4-3f1c-4dd5-9aaf-6aa8f8972d60` (Neon, Antigravity —
check `idle` before messaging). Creative lead Neon: `d782bc32-3567-4e12-991a-37d6e0623058` (Antigravity;
its sessions have closed twice — if `closed`, ask the lead to revive it). Fable (technical designer):
`b08eb958-bded-49d2-ae13-568da6902fff`.

## How the work runs
- One worktree + branch per unit (`../spellpaint-<unit>`), Opus 5.5 at medium effort, briefed with the
  common rules block (see any create_agent prompt in this session's units: worktree, read-first,
  contract procedure, shared machine, hold scope, report format, handoff doc).
- **Contract changes** (public types in sim/content/proto/ui, deps, Cargo.lock): implementer makes a
  standalone commit based on `main`, PM cherry-picks it onto `main` after a quick clippy/test, routes
  semantics to Fable (who replies "objections only" or edits `docs/tech-architecture.md` in the main
  checkout for the PM to commit), and announces it to affected tracks with `activeTurnBehavior: steer`.
- **Fable edits docs in the main checkout, uncommitted.** Before cherry-picking/merging on main, check
  `git status`; stash around a pick if Fable's edit is in flight, or commit it with Fable's trailer.
- **Merging a track:** `git merge --no-ff <branch>` on main, then `CI_HEADLESS=1 CI_JOBS=4 scripts/ci.sh`.
  For client tracks, merge `main` into the track's worktree (warm Bevy target), run full
  `CI_JOBS=4..6 scripts/ci.sh` there plus `cargo nextest -p client`, then `git merge --ff-only` on main.
  Bevy cold build ≈ 5 min; never build Bevy in the main checkout.
- **Neon (Antigravity) sometimes ends its turn before committing;** verify its worktree, run the test it
  was waiting on yourself, and commit with `Co-Authored-By: Gemini 4 Neon <noreply@google.com>`.
- **Sessions with context > ~250k** get a fresh implementer for the next unit; the old one writes or the
  PM transcribes a `docs/handoff/<unit>.md` and the old one answers questions.
- The machine is shared (other projects push load to 25–30). `CI_HEADLESS` exists for that; don't let
  agents wait indefinitely for load < 12.

## Model routing for new spawns (lead, 2026-12-10)
Preserve the Claude subscription. New implementers: **`antigravity-acp-2/gemini-4-neon-high`** first
(`modeId: "auto"`, `thinkingOptionId: "high"`, `features: { auto_accept: true }`; verify on the first
spawn that it can run `nix develop` / `cargo` — Antigravity's `run_command` sandbox has had a
"connection reset by peer" bug). Fallback: **`codex/gpt-6.1-sol`** (`modeId: "auto-review"`,
`thinkingOptionId: "high"`). Reserve: `antigravity-acp-2/claude-opus-5-5-medium` only for a hard sim bug
if Claude runs out. Never `claude-api`. Antigravity sessions: check `idle` before messaging.
**Confirmed 2026-12-10:** an Antigravity implementer could not run any shell command ("connecting to
sandbox server: read unix @->@: recvmsg: connection reset by peer"), so shell-heavy implementers go to
Codex. Codex's sandbox is the agent's workspace cwd: register the worktree as a Paseo workspace first
(`create_workspace {isolation: local, path: ../spellpaint-<unit>}`) and pass its `workspaceId`.
**But Codex returned `401 Unauthorized` (not logged in; `codex-sub-usage` also fails)**, so Integration 1
runs on `claude/claude-opus-5-5` medium. Until Antigravity's sandbox or Codex login is fixed, Claude is the
only working implementer provider.

## State at handoff (refreshed 2026-12-10, after Integration 1)
Merged on `main`: every Wave 1/2 unit plus A4 (SIM_VERSION 5, mirrored duel spawns) and **Integration 1
(41a70dc): the game is playable locally.** Release build served at http://127.0.0.1:8090/ from
`/storage/projects/spellpaint-play` by the Paseo terminal `brimstroke-play-server`
(`b58ab021-71eb-4cd3-ae4e-4694689858ba`); keep it up (the lead shared the URL with the operator as a
pre-QA preview). Rebuild: `trunk build --release` in `../spellpaint-int1` (warm Bevy target), copy `dist/`
to `/storage/projects/spellpaint-play`.
In flight (Claude Opus medium; the only working implementer provider):
- **E2** `766ed9df-36af-4c83-8796-395fbfb346e9` (`../spellpaint-e2`): `sp match` turn-file CLI for LLM
  playtesters, rules primer, runbook, transcripts, `sp match summarize`.
- **T1** `10e3bead-32b7-44e0-949e-6ce865ee65ef` (`../spellpaint-t1`): musl static relay, wss in WsNative,
  deploy package verified with local Docker, `docs/deploy/gate-request.md` for the Concierge. No Fly commands.
- **Neon** reviewing Integration 1 screenshots (`/home/intendednull/concierge/artifacts/spellpaint/int1/`).

## Update (later 2026-12-10)
E2, P1 (Ember Dart self-burn, SIM_VERSION 6) and QA1 merged. QA1 gate PASS on stability; 18 findings →
P2a (agent/CLI feedback, `24387a51-…`, `../spellpaint-p2a`) and P2b (sim: boxed-in softlock F1 — the one
blocker — damage attribution, `bf21dfac-…`, `../spellpaint-p2b`) running in parallel; Neon asked for a fun
review, a map redesign spec for F5 (enemy unreachable from spawn on both maps) and a side-edge ring-out
ruling (F4; forward it to P2b, which made it a one-line flag). T1 (`10e3bead-…`) still running. When P2a+P2b
+ map fix land: QA2 re-run (same coordinator pattern, `docs/playtest/llm-playtest.md`), then report
"verified playable" to the lead.

## Update (evening 2026-12-10)
Merged since: P2a, P2b (SIM_VERSION 8: maps redesigned, bottom-only ring-out, longer lobs, damage
attribution), T1 (musl/wss/deploy package + `docs/deploy/gate-request.md`), QA2 (gate PASS again; 12 new
findings N1–N12). Running: **P3a** (`11c96cf4-…`, `../spellpaint-p3a`: controller/CLI/bot). Waiting on
Neon (d782bc32) for three calls (fire damage numbers, Apothecary mortar lane, Gallows edge pocket) → then
spawn **P3b** (sim N2 death-check timing + those content/map edits; re-record corpus once). After P3a+P3b:
optional QA3 round, then Integration 2 (online: client rooms via relay/WsWeb, P2P fallback, `sp join` LLM
seat, Suite B real) and the Concierge deploy gate. Served build at :8090 is current as of 109ad2c; rebuild in
`../spellpaint-p1` after client-visible merges.

## Next
1. **QA gate (before telling the lead "verified playable"):** LLM playtests via `sp match`:
   - Claude seats: Agent-tool subagents (haiku / sonnet / opus) run `sp match` with Bash per the runbook.
   - Gemini seats (lead's instruction): Antigravity can't run shell; the **driver** (a cheap Claude agent or
     the PM) runs `sp match observe`, writes the observation to a file, prompts an idle Gemini playtester
     to read it and reply with a TurnPlan JSON, then runs `sp match act`. Gemini Neon vs Claude Opus etc.
   - Summarize with `sp match summarize`; Neon fun review on transcripts; fix must-fixes; report to the lead.
2. **Integration 2 (online):** after T1 + E2 merge — client online rooms through the relay (WsWeb), P2P
   WebRTC fallback (F3), `sp join` LLM seat (claim token), Suite B on the real relay, local Docker relay
   e2e. Then the Concierge deploy gate (`docs/deploy/gate-request.md` + operator OK). No Fly commands before.
3. Backlog worth scheduling soon: wizard sprite upgrade (Neon's highest visual ROI), element colours on
   wand tips/projectiles, SwiftCast audio binding, bot balance (Apothecary mirror draws), Neon's content
   tuning pass (83 TUNE marks) once playtests give feel data.
