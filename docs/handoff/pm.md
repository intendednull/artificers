# PM handoff (Opus PM `a9608c84-a1f1-4d9a-87c8-5d72e97a30c1`), written 2026-12-10 before Integration 1

For a successor PM. Read `AGENTS.md`, `docs/status.md` (roster + backlog, the live board) and the
unit handoffs in `docs/handoff/` first. Lead: `caa75341-bce0-4e83-ab93-03ac2d818ccd` (Gemini 4 Neon, Antigravity —
check it is not `running` before messaging; see `docs/lead-handoff.md`). Creative lead Neon: `ae3cb452-e112-4151-b63d-c40389ae5252` (Antigravity;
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

### Routing update (operator directive via Concierge → lead, 2026-12-11) — supersedes the above
**All NEW implementer units go to `antigravity-acp-2/gemini-4-neon-{medium|high}`** (Gemini allowance ~88% unused,
resets 2026-12-14 00:46 UTC). In-flight Claude sessions (I2a, I2b, I2c) finish their current unit; don't interrupt.
- Settings: `modeId: "auto"`, `features: { auto_accept: true }`, `thinkingOptionId` `high` for Bevy/client/net
  wiring or hard sim work, `medium` for straightforward fixes/tests. Verify `runtimeInfo.model` with
  `get_agent_status` right after launch. Check the session is not `running` before every message (ISS-012).
- **Shell:** the Antigravity command sandbox is broken on this host. Brief every Neon implementer that
  `run_command` with **`BypassSandbox: true`** (under `auto` + `auto_accept`) works for `nix develop`, `cargo`,
  `trunk`, `git` and tests, and is the operator-sanctioned route until the sandbox is fixed.
- **Neon implementers end their turn while a build runs in the background, and Antigravity does not wake them
  when it finishes.** Brief them to run builds and tests in the foreground and stay in-turn. If one stops anyway,
  wait on the build's PID (`while kill -0 PID; do sleep 10; done` in a background Bash; never `pgrep -f` a
  pattern that matches the waiting command itself), then re-prompt the agent.
- Neon implementers sometimes end a turn before committing: verify the worktree, run the test yourself, and commit
  with `Co-Authored-By: Gemini 4 Neon <noreply@google.com>`.

## State at handoff (refreshed 2026-12-10, after Integration 1)
Merged on `main`: every Wave 1/2 unit plus A4 (SIM_VERSION 5, mirrored duel spawns) and **Integration 1
(41a70dc): the game is playable locally.** Release build served at http://127.0.0.1:8090/ from
`../spellpaint-play` by the Paseo terminal `brimstroke-play-server`
(`b58ab021-71eb-4cd3-ae4e-4694689858ba`); keep it up (the lead shared the URL with the operator as a
pre-QA preview). Rebuild: see "Preview build" below.
In flight (Claude Opus medium; the only working implementer provider):
- **E2** `766ed9df-36af-4c83-8796-395fbfb346e9` (`../spellpaint-e2`): `sp match` turn-file CLI for LLM
  playtesters, rules primer, runbook, transcripts, `sp match summarize`.
- **T1** `10e3bead-32b7-44e0-949e-6ce865ee65ef` (`../spellpaint-t1`): musl static relay, wss in WsNative,
  deploy package verified with local Docker, `docs/deploy/gate-request.md` for the Concierge. No Fly commands.
- **Neon** reviewing Integration 1 screenshots (`<concierge>/artifacts/spellpaint/int1/`).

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

## Update (2026-12-11, after the Claude weekly-limit pause)
- Merged since: P3a, P3b, P3c (SIM_VERSION 10). Lead is now `caa75341-bce0-4e83-ab93-03ac2d818ccd`.
- **Integration 2 running:** I2a `a595fcd5-…` (`../spellpaint-p1`, `i2a-relay-rooms`), I2b `4999779f-…`
  (`../spellpaint-i2b`, `i2b-p2p-webrtc`; web-sys contract on main 62543f5), I2c `37b0365c-…`
  (`../spellpaint-i2c`, `i2c-sp-join`; proto claim-token contract to cherry-pick + route to Fable).
  All three hit the Claude weekly limit on 2026-12-10 and were resumed on 2026-12-11.
- **Disk (2026-12-11): `/storage` hit 99 %; `/home` has ~377 GB free.** Put heavy build output on /home:
  `CARGO_TARGET_DIR=~/.cache/spellpaint-target/<purpose>` (stage-deploy.sh honours it). Don't create worktrees
  with cold Bevy targets on /storage. Prune `target/*/incremental` in idle worktrees.
- **Preview build (:8090):** build in a detached worktree with `CARGO_TARGET_DIR=~/.cache/spellpaint-target/play`
  (the old `../spellpaint-play-build` was removed for disk). `git worktree add --detach <dir> main`, then
  `nice -n 10 nix develop -c trunk build --release --cargo-profile web` there (**`--cargo-profile web` is
  the shipped profile**; plain `--release` gives a 45 MB wasm instead of ~27 MB), then
  `rsync -a --delete ../spellpaint-play-build/dist/ ../spellpaint-play/`. Server: Paseo
  terminal `brimstroke-play-server` running `python3 -m http.server 8090 --bind 127.0.0.1` in
  `../spellpaint-play` (re-create it after a reboot).
- Claude usage: three parallel Opus-medium implementers burned through the weekly limit in one evening;
  keep parallelism ≤ 3 and expect to pause again.

## Update (2026-12-12, after deploys #1–#2)
- **Live:** https://brimstroke.fly.dev (app `brimstroke`, org `<org>`, sjc, 2 Machines, scale to zero). Deploy
  #1: Integration 2 + P5, at 5509e66. Deploy #2: F1 + V1, at a980de9. Evidence is in
  `docs/deploy/fly-spike-results.md` and `docs/status.md`.
- **Deploy procedure:**
  1. Merge; run full CI, the walker A–F and `--relay` (Suite B) in the warm `../spellpaint-p1`.
  2. `CARGO_TARGET_DIR=~/.cache/spellpaint-target/deploy scripts/stage-deploy.sh --smoke`.
  3. Confirm **0 live rooms**: `flyctl machines list` shows all stopped. Other people play here, so wait for
     autostop; don't deploy over a live room.
  4. `CARGO_TARGET_DIR=… STAGE_REUSE_WEB=1 deploy/deploy.sh --org <org> --app brimstroke --token-path
     $TOKEN_PATH --i-have-the-gate`. It builds the image
     locally (the app-pinned token can't use Depot) and now starts every Machine first, so a drain can hand rooms
     off (Concierge-approved).
  5. Smoke the live site; refresh :8090 with `rsync -a --delete --exclude '*.br' deploy/stage/dist/
     ../spellpaint-play/`.
  6. Report to the lead for the Concierge.
- **Every flyctl call:** `FLY_API_TOKEN="$(cat "$TP")" flyctl … --app brimstroke`. Never the user-wide login. Never
  another app.
- **Live testing tools:**
  - `RELAY_ORIGIN=https://brimstroke.fly.dev node scripts/ui-walk.mjs --e2e` (two browsers on Fly);
  - native `sp host https://brimstroke.fly.dev --dir D --bot tactical` + `sp join wss://brimstroke.fly.dev
    --room R --token T --dir D2 --bot easy`, with sp built `--features online`;
  - relay logs: `relay: join machine=… outcome=…`.
- **Merged since deploy #2:** H1, the room handoff on drain plus the find_for_join warming fix. **Deploy #3
  + a live handoff check have lead GO (2026-12-12).** The check is a two-browser match on Fly plus a second
  rolling deploy during it; expect a handoff log, both clients finishing with the same hash, and autostop
  back to 0 afterwards.
- **Queued:** music integration, waiting on the operator's model pick (demos under
  `<concierge>/artifacts/brimstroke-music-demos/`).
- **Backlog worth doing next:** a QA4 LLM playtest on SIM 10 plus the online path; Neon's content tuning pass;
  a Bevy feature audit (26 MB wasm); rematch for relay/P2P; reload keeping the seat (localStorage); a `?room=`
  deep link; Firefox P2P interop.

## Lessons (2026-12-12)
- **Run the tests before picking a contract onto main, not just `cargo check`.** M1's early contract (dropping
  `Act::Cast.overcast`, renaming ui ids) compiled but broke 4 tests on main; it was reverted (22873fe) and M1 merges
  whole. Behaviour-changing contracts are better merged with their unit than picked early.
- Repro tests that replay recorded playtest logs (`playtests/r3-*`) break on every SIM_VERSION bump; ignore and
  re-derive them at the bump (patch at `~/.cache/spellpaint-pm/sim11-ignore-r3-tests.patch`, also described in status).
- The repo is public at github.com/intendednull/brimstroke (MIT OR Apache-2.0). **Push procedure (operator,
  2026-12-12):** the PM pushes **only `main`** to `origin` after each merged batch. Never force-push; branches and
  worktrees stay local. Before each push:
  `nix shell nixpkgs#gitleaks -c gitleaks git --log-opts=<last-pushed>..main --redact`, plus
  `git merge-base --is-ancestor $(git ls-remote origin refs/heads/main | cut -f1) main`. Last pushed: see
  `git ls-remote origin refs/heads/main`. Keep tracked files free of local paths, org slugs, private IPs
  (AGENTS rule 10).

- **Never resolve a conflicted file with `git checkout --theirs/--ours`:** it takes that side's *whole* file and
  silently drops the other side's non-conflicting hunks (the M1 merge lost C4's aim 150→170 in match_cli and a test
  failed). Resolve per hunk, then `git diff <other-branch> -- <file>` to confirm nothing was lost.
- **A branch that forked before another unit merged cannot see that unit's new code.** U1's roster tests built
  `HudWizard { mana }`; M1 deleted the field. Run the full CI on the combined tree, never only the branches'.
- `scripts/p2p-proof.sh` now honours `CARGO_TARGET_DIR` (7e12fe5); CI with a /home target dir works end to end.
- C4 and M1 both rewrote the r1/r2/r3 QA3 repro tests to use fresh `sp match new` matches, so the SIM-11 ignore
  patch was not needed and future SIM bumps no longer break them.

- **Antigravity agents told to "wait if load > 12" tend to end their turn instead** (Q4F did) and are never woken.
  Brief them with an explicit foreground loop: `while [ "$(cut -d' ' -f1 /proc/loadavg | cut -d. -f1)" -ge 12 ]; do
  sleep 30; done`, and re-prompt any that stop.

- **Default is local execution** (operator, 2026-12-12): builds, tests, merge gates and walks run on this machine,
  `nice`d, keeping the 1-minute load under ~12. Fly hosts only when the operator asks for the machine; afterwards
  verify `fly-dispatch ls` and `fly-dispatch compute ls` show 0 of our hosts.
- **Remote gates when the operator needs the machine:** `fly-dispatch compute run` hosts keep the Nix store on a
  small root filesystem, so the full dev shell fails with "No space left" even with `disk=`. Use an agent host via
  `fdx` instead (store on the volume): `FDX_FLY_DISPATCH=<newer fly-dispatch bin> fdx up NAME --needs disk=120G`,
  `fdx sync NAME <worktree>`, `fdx run NAME -- nix develop -c ./gate.sh`, `fdx down NAME`. A full gate (CI + 4
  walks) took about 45 min on 8 vCPU from a cold store.

## Resume point (2026-12-12 ~19:00 local, before compaction)
- **Live on runebreak.fly.dev:** `a5fcce7` (music1 branch = live `4ccbd0b` P0 fix + Music-1). P0 (Adreno 650 compressed
  sprite UVs) fixed by `sprite_fix.rs`; Music-1 streams 19 ACE-Music tracks. **Open operator decision:** where the
  ACE Music attribution link goes (README and/or in-game Credits), per its licence §3; `web/music/CREDITS.md` has
  the terms.
- **main** = `3a88936` (SB-0 `31456af` SIM 13 / PROTO 4, Nat-2 `15bf672`, QA5 docs, Fable's tech §1 row). Not deployed
  since SB-0 (placeholder books): next deploy goes out after SB-1+SB-2 land.
- **Integration branches (committed, not yet on main):**
  1. `int-content` in `../spellpaint-int`: Codec-1 + Prof-1-pure + PM fixes (profile tests on format-2 Skin; XXH3 →
     workspace `xxhash-rust`; `check-deps.sh` allows `content -> xxhash-rust`). **Background gate running** (task
     `bp00zgtxs`, log `~/.cache/spellpaint-pm/int-content{,.ci,.walk}`): first run failed only on check-deps (fixed).
     **Gate result (2026-12-12 ~19:20): GREEN.** `ci.sh` all green (check-deps ok, 382 headless + 33 wss + 3
     join_e2e + 70 client tests), walk A–F 337/337, 0 layout findings, 0 console errors. **Next action:**
     `git merge --no-ff int-content` into main (main has only Fable's tech §1 doc commit + PM docs since).
  2. `int-music` in `../spellpaint-int2`: `ac2dc85` = main + Music-1 (no conflicts; workspace + wasm compile clean).
     Merge after int-content, then **one full CI + walk A–F on the combined main**, then gitleaks + push.
- **Merge queue after that (lead hands over finished branches; PM gates on the merged tree with the full `ci.sh`):**
  SB-1+SB-2 combined commit (SB-2 `544bf0a3` is merging SB-1 `6c4b75e` + fixing 2 agent tests) → **SB-4** `152b267`
  (data only, SIM 13) → Docs-Align `138f37c` (`rules-primer.md` is `include_str!`'d by harness: after SB-2) →
  Items-1-codec `c98d133` → Replay-1-core `c33dc72` (swap its XXH3 to `xxhash-rust`; add `proto`/`net ->
  xxhash-rust` to check-deps and ask Fable for tech §1) → SB-3 `25138866` (running) → **SB-5** `0f63e80` **only with a
  SIM_VERSION bump** (it changes existing behaviour, e.g. sky cull; takes the next free number vs Lives-1). Q5-1 fix
  unit is running under the lead. Then deploy, release tag if `sim_id`/PROTO changed (AGENTS rule 5).
- **Lead-driven, arriving later:** **Audio-Polish** `7b1b8eff` (`../spellpaint-audio-polish`, branch `audio-polish` off live
  `music1` `a5fcce7`): silences the synth `rain`/`cellar_wind` beds and legacy score under ACE tracks, instant menu-music
  start on the first gesture, "ACE Music" (https://acemusic.ai) credit in README **and** the in-game Settings
  (operator decision). Deploy it straight from its branch (same live base), then merge with `int-music`. **When merging
  music1/audio-polish onto main (which has Nat-2): native builds start menu music at launch with no gesture gate**,
  with `--no-audio`/`RUNEBREAK_NO_AUDIO` speaker safety intact (operator). **Q5-1** `95b78aa6` (`../spellpaint-q5-1`,
  `q5-1-bot-migration` from main `3a88936`): relay bot-AI admin migration fix (`proto`/`net`/`relay` + `relay_e2e` test).
  SFX rework is held for the Concierge's SFX research.
- **Other open items:** Nat-0's GitHub dry run failed on Linux (macOS-arm cancelled): fix later. Flaky test
  `relay_e2e` reconnect under load (backlog). Merged worktrees to remove after landing: `../spellpaint-music`,
  `-int`, `-int2`, `-codec1`, `-prof1-pure`, `-sb1`, `-sb2`, `-items1`, `-docs-align`, `-replay1`, `-noita-runes`.
- **Ownership:** PM drives merges/deploys and its own units; the lead drives the Neon fan-out (SB-1/2/3, Codec-1,
  Prof-1-pure, Items-1, Docs-Align, Replay-1, Noita-Runes, Q5-1) and hands finished branches to the PM.
- Deploy: `deploy/deploy.sh` with the runebreak token by path (private memory `fly-deploy-runebreak`); light rollout.
