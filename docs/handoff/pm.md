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

## State at handoff
Merged on `main` (all green, INV-2 native==wasm on 3 golden replays): U0, A1, A2, A3, B1, B2(+b), C1, C2,
C3, D1, E1, F1, F2, G1(+b), G2. In flight: D2 (`a7715d3e-…`, `../spellpaint-d2`, browser walker A–F green
at both sizes), A4 (`9e5ed58f-…`, `../spellpaint-a4`: duel spawn order — both duel wizards spawned on the
left half — burn stacking, INV-6 crust, StatusApplied refire, corpus re-record). `../spellpaint-c3` is kept
for its warm Bevy target (reuse for Integration 1).

## Next: Integration 1 (local playable)
Goal: from the real title screen in the browser, Quick Duel vs bot and hot-seat duel on both starter maps,
real HUD, audio, juice; Suite F passing in the browser; an LLM-drivable bridge. Wire: D1/D2 UI model
services → real content catalog (B1/B2), real sim via `content::local_start`/`resolve`, `RoomCore` over
`Loopback` + `net::Session` + `Lockstep` (F1/F2), bots from `agent` (E1) for bot seats, HudFacts from
`sim::view`, `juice::Callout` → `HudFacts.callout` (remove C3's Text2d banner), shared Fonts resource,
`window.__brimstroke_game` bridge for LLM seats (observe / TurnPlan / Controller). Then QA gate: UI walk
A–F headless + browser, multi-model LLM playtest (E2), Neon fun review, report to the lead.
Before Integration 2 (online): toolchain unit (musl target + TLS for `wss://`), then the Fly gate
(`docs/deploy-conventions.md`: Concierge `30835b7b-da59-470f-b618-5a079c710fbf` + operator approval).
