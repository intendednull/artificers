# AGENTS.md: Artificers (repo `artificers`)

Shared conventions for every model working here (Claude Opus / Fable, Gemini Neon, others).
`CLAUDE.md` and `GEMINI.md` are symlinks to this file; edit only this one.

Artificers is a free 2D browser party sandbox with reactive falling sand. Players duel in turns
with a short retreat window or cast together in real-time Live Trials. At the Runic Anvil,
**Artificers** spend a shared **100 points** on modular spells across seven equal shortcuts.
They can try spells in the practice cavern or face other players in the **Runic Simulator**.

The **post-civilization runic artifice** style combines weathered ruins, salvaged bronze and
glowing ancient runes with warm synth-acoustic music (`docs/handoff/world-direction.md`).
Earlier specs still say "occult noir", "wizard" and "wand". The game and its public repository are named **Artificers**.
The production address is artificers.fly.dev. Crate and folder names stay title-neutral.

## Read first

| Doc | Owner | What it settles |
| :--- | :--- | :--- |
| `docs/tech-architecture.md` | Fable (technical designer) | Crates, determinism rules, schemas, netcode, LLM interface, toolchain, build plan (§7) |
| `docs/creative-design.md` | Neon (creative lead) | Mechanics, materials, maps, phased scope (§7) |
| `docs/emitter-spellcraft.md` and `docs/element-reactions.md` | Spellcraft | Current workshop, spellbook, movement and reaction rules |
| `docs/ui-and-audio-spec.md` | Neon | Art direction, palettes, procedural audio, full UI map with `UiQaId`s, UI-walk suites A–F |
| `docs/deploy-conventions.md` | Concierge | Fly.io rules and the deploy gate |
| `docs/status.md` | PM | Who is doing what now, and the backlog |

Specs win over memory. If code and spec disagree, raise it with the spec's owner rather than
silently picking one.

## Roles

The lead works on **Claude Opus 5.6**. From 2026-12-26 new units go first to **GPT-6.3 Astra** (hard implementation, tuning, netcode,
design and UI, critical reviews) and **Gemini 4 Neon** (well-described implementation, tests, refactors, docs, data analysis; no design or
UI), and to Opus 5.6 where those fall short. A review comes from a different model family than the author. League entrants use the
model the operator names.

- **Project lead:** `67258b75-035b-4817-936d-609c149ad75c` (Claude Opus 5.6, from 2026-12-21). Also holds
  the PM, technical design and creative lead duties named in this file until they are delegated:
  sequencing, worktrees, QA gates, contract types, architecture, look, feel and fun.
- **Concierge:** `8dda1dc0-f1e0-49fa-939d-b3304a10b949`. The route to the operator for one-way doors,
  money, security and renames.
- **Workers:** started by the lead for one unit each. `docs/status.md` lists who is active.
- **Earlier team (historical ids in older docs):** leads GPT-6.3 Astra `e62f213c`, `21870d87`, then Neon
  `86bb9575`, `caa75341`; PM `a9608c84`; technical designer Fable `b08eb958`; creative lead Neon `ae3cb452`.

Message each other with `send_agent_prompt`. When you finish a unit, report to whoever briefed
you: outcome first, then evidence (commits, commands and their output), then decisions needed.

## Hard rules

1. **The sim is deterministic and integer-only** (tech §2.2): no floats, no `HashMap`/`HashSet`,
   no `std::time`, no `rand`, no threads, no `usize` reaching state/hash/serialisation, bounded
   per-tick work, never panic on input. Bump `SIM_VERSION` on any behaviour change. Lints enforce
   most of this; do not silence them.
2. **Only `client` depends on Bevy.** Respect the crate dependency table (tech §1).
3. **Toolchain comes from the flake.** `nix develop` (full) or `nix develop .#headless` (sim,
   harness, relay). No `rustup`, `cargo install`, `npm -g` or other imperative installs. The
   operator's shell is fish; scripts are bash with a shebang. Record `rustc --version` beside any
   benchmark or determinism result. One exception: GitHub release runners (native builds, Nat-0/Nat-4) use the
   toolchain pinned in `rust-toolchain.toml`, which must match the flake's.
4. **Shared machine.** Check `uptime` before heavy builds, browser suites or soak runs; keep the
   1-minute load under ~12. Run heavy builds, full suites and CI one at a time across all worktrees:
   `flock /tmp/artificers-build.lock nice -n 10 env CARGO_BUILD_JOBS=5 CI_JOBS=4 NEXTEST_TEST_THREADS=4 <command>`. Prefer `nix develop .#headless` + `cargo nextest -p <crate>` for the
   inner loop. **The operator can hear this machine's speakers:** always launch test browsers with
   `--mute-audio` (WebAudio still runs, output is silent; every helper in `scripts/` does), never play audio in
   Paseo browser tabs, and if a test truly needs audio output, route it with `PULSE_SINK` to a null sink (ask the
   Concierge if one has to be created) (operator, 2026-12-12).
5. **Git.** Develop in your assigned worktree and branch (`../artificers-<task>`).
   **Any agent may merge its work into `main` and push `main` to `origin`
   (github.com/intendednull/artificers) without PM approval.** Use the main checkout for integration.
   Fetch first, preserve other agents' changes and publish only your intended batch. Before
   every push, run `gitleaks git --log-opts=<last-pushed>..main --redact` on the new commits. Never
   force-push. Feature branches may be pushed for GitHub's free runners
   (from 2026-12-26), after a scan of their whole new history for secrets, local paths, private notes and
   personal details; the lead has the script. Full checks, builds and simulations run there, on standard
   runners only. Performance numbers come from a quiet local machine. For **release tags**, a deploy that
   changes `sim_id` or `PROTO_VERSION` is tagged at the deployed commit, which publishes native builds
   (`docs/handoff/native-spec.md`). Credit the model that actually wrote the
   commit with a trailer, e.g.
   `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` or
   `Co-Authored-By: Gemini 4 Neon <noreply@google.com>`.
6. **Dependencies and contract types change on `main` only**, through the PM, so `Cargo.lock`
   and `flake.lock` never conflict between worktrees. Ask the PM; don't add crates in a track.
7. **Fly.io.** Deploy only our app (`artificers`). Each push to `main` deploys automatically
   through `.github/workflows/deploy.yml`. For manual deployment use `deploy/deploy.sh` with an
   app-scoped token passed as a file path (never a value, never in git). No `fly apps create`/`launch` or
   storage provisioning without the Concierge. **Rollout is light (operator, 2026-12-12):** "we don't need to
   worry about breaking the live game." Ship to artificers.fly.dev freely and iterate; rough edges in
   production are fine; deploys are **not** gated on zero live rooms or long post-deploy verification. The real
   safety rules stay: no secrets, app-scoped tokens by path, never touch anything outside our app, gitleaks
   before pushes, and a **critical security review** before shipping auth or player-data code (Prof-2, Share-3,
   Community Gallery).
8. **Hold scope.** Do the unit you were given. Log other findings in `docs/status.md` →
   Backlog (or in your report) with enough context to pick up later.
9. **Everything ends with something that runs:** tests, a fixture, a headless match, a walk
   suite. Report the exact command and its output.
10. **Keep the repo publishable.** It is public at github.com/intendednull/artificers under
    MIT OR Apache-2.0 (operator, 2026-12-11). Never commit secrets, token values, private
    credentials or private data, and keep tracked files free of absolute local paths (home or
    `/storage` paths, token paths, concierge notes/artifacts), Fly org slugs or other app names,
    private IPs (use RFC 5737 `192.0.2.x` / `203.0.113.x` in fixtures) and host network details.
    Use placeholders such as `$TOKEN_PATH`, `<org>`, `<concierge>/…` or repo-relative paths. Record the license of every Cargo
    dependency, bundled asset (fonts, images, sounds) and any generated content's source model
    (e.g. a soundtrack's music model), so the repo stays cleanly releasable.
11. **Build features first, then work out how to present them simply.** Simplifying the presentation
    is a pass that comes after the feature work. Never hold back or cut a feature to keep the UI simple
    up front (operator guideline, 2026-12-12).
    **Depth is intuitive and optional:** the game should run deep, but intuitively and optionally. A new
    player can pick it up and have fun straight away; a player who wants to can go creative and deep.
12. **Wildly OP, chaotic party-game balance.** Tune for spectacle, big swings, absurd chain reactions and funny
    outcomes over tight competitive fairness. A dramatic one-turn KO or a runaway chain reaction is a feature,
    not a bug to nerf, as long as matches stay fun and readable. Apply this to spell, cooldown and damage
    tuning and to QA/playtest and soak rubrics: judge crashes, softlocks, readability and fun, not burst KOs or
    seat skew as competitive-balance bugs (operator guideline, 2026-12-12).
    **Self-damage is a core and funny part of the game** (operator, 2026-12-22). Don't warn players that a cast may hit
    them, and don't treat hurting or knocking yourself out as a bug to design away.
13. **QA and playtest coverage is a standing track, not one-off rounds.** Widen it every cycle: automated suites
    and live agent exploration, rendered browser visual playtests, more seeds, maps and map sizes, 5+2
    spellbooks, player counts, relay and P2P, desktop and mobile-landscape viewports, and real-device mobile
    smoke checks once Mobile lands. Turn each real finding into a permanent automated regression test. Track it
    in `docs/playtest/coverage-map.md` (covered vs uncovered; finding → test) and
    `docs/playtest/known-issues.md` (suppression and regression-watch ledger). Judge findings under rule 12
    (operator directive, 2026-12-12).
14. **Measurements run without a human in the loop.** Every measurement the project relies on
    (performance, latency and network behaviour, visuals, mobile and device behaviour, balance and
    playtest signals) must be reproducible by an agent or collected automatically: scripted harnesses
    and walks, headless or emulated devices, synthetic network conditions, and anonymous aggregate
    telemetry. A check that needs a person to run or reproduce it is not done until it has an automated
    equivalent, so re-measuring never waits on anyone (operator, 2026-12-21).

## Layout (target, tech §1)

```
crates/{sim,content,proto,net,agent,ui,harness,relay,client}
content/   RON data: materials, reactions, statuses, modules, render, theme, audio, spellbooks, levels
web/       trunk shell        deploy/  fly.toml, Dockerfile, deploy.sh        tests/  golden replays, CA fixtures, UI suites
```
