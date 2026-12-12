# Project Lead Handoff: Brimstroke (`spellpaint`)

**Updated:** 2026-12-11 20:29 PST  
**Current Lead:** `caa75341-bce0-4e83-ab93-03ac2d818ccd` (`antigravity-acp-2/gemini-4-neon`, high effort)  
**Previous Leads:** `1bfbada4-3f1c-4dd5-9aaf-6aa8f8972d60` (pruned), `bf3013a0-531e-4543-ae4f-c30d00a7ef24` (retired with account 1)  
**Repo:** `https://github.com/intendednull/brimstroke` (public, dual-licensed `MIT OR Apache-2.0`)

---

## 1. Current Phase & Live State (2026-12-11)

- **Live production app:** `https://brimstroke.fly.dev` (Fly app `brimstroke`, region `sjc`, scale-to-zero `min_machines_running = 0`, shared IPv4 + IPv6 free).
  - **Deploy #1** (`5509e66`): Integration 2 (`I2a` online relay rooms, `I2b` WebRTC P2P fallback, `I2c` `sp join` LLM seat) + `P4` (QA3 fixes) + `P5` (UI polish).
  - **Deploy #2** (`a980de9`): `F1` (reliability: `sp host https`, per-Machine join logs, first-join cold-lookup retry) + `V1` (4 archetype wizard sprites, element colours, SwiftCast audio, P2P GUEST badge; Neon STRONG GO).
  - **Deploy #3** (`28f802e` + spike proof `747e935` / `0019c24` in `docs/deploy/fly-spike-results.md`): **H1 live-room drain handoff** proven end-to-end on Fly — a 30-turn two-browser match survived a live rolling deploy with **two mid-match room handoffs** (`857591 → 8e720` and back), converging to identical final hash `f150ebe6f99630ba` with `0` console errors; direct `fly-replay` proven (`outcome=replayed` → `welcomed via=fly-replay`); both Machines auto-stopped back to `0` running; `flyctl logs` scanned clean (no tokens).
- **Public GitHub repo (`origin` = `https://github.com/intendednull/brimstroke`):**
  - Open-sourced under `MIT OR Apache-2.0` (`0fe25a1`); public-repo hygiene cleanup (`76609b2`, no history rewrite) pushed fast-forward to `origin/main` after clean `gitleaks` scan.
  - Standing rule (`AGENTS.md` rules 5 & 10): only PM pushes `main` to `origin` after each merged batch, always preceded by `gitleaks git --log-opts=<last-pushed>..main --redact`; feature branches/worktrees stay local; never force-push; keep tracked files free of absolute local paths, `$TOKEN_PATH` values, org slugs (`<org>`), other app names, private IPs (use RFC 5737 `192.0.2.x` / `203.0.113.x`), and host network details.
- **Active work — Playtest Iteration 1** (from operator + friend's live playtest on `https://brimstroke.fly.dev`; spec + Fable/Neon rulings in `docs/handoff/playtest-iter-1.md`):
  - **Wave PI1-A (Features first, running on Gemini Neon worktrees, wrapping up final CI):**
    - **M1:** Drop mana & Overcast completely; pure complexity-derived per-wand cooldowns (`1–4 → 0`, `5–6 → 1`, `7–8 → 2`, `9–10 → 3`), `SpellbookError::NoZeroCdWand` (`err.forge.no_zero_cd`), INV-12 fuzz invariant, `PROTO_VERSION 3`, `badge.hud.cast_warn`, `toggle.sandbox.no_cooldowns`.
    - **C4:** Chain Reaction Overdrive — fix `Sim::explode` crater liquid-erasure / missing 1-in-4 secondary gunpowder detonation / missing rim Wood ignition, per-blast ember/halo % in `blasts.ron`, `CONDUCT_RADIUS 90 → 120`, Acid/Wood/blast RON tuning, overhead hazard rigs on both maps, 64×64 gunpowder perf fixture. Merges back-to-back with M1 on combined `SIM_VERSION 10 → 11` with single replay corpus re-record.
    - **U1:** Player Identity — Lobby→HUD `player_color` bars + real names + `(You)`, persistent world-space bouncing `▼ YOU` marker + tick-0/turn-start concentric ring pulse, high-contrast `YOUR TURN` vs muted `<Enemy>'s Turn` + dimmed off-turn dock. Needs Neon visual GO before merge.
  - **Wave PI1-B (Queued immediately after PI1-A, per `AGENTS.md` Rule 11):**
    - **U2:** UI Simplification Pass (Play-first Title hierarchy, Lobby collapsed-by-default `btn.lobby.toggle_rules` `Match Rules ▸` drawer, stripped single-pill Match HUD, zero features cut).
    - **Clipboard + Rejoin unit:** Real browser clipboard (`navigator.clipboard` + paste event, fixing desktop P2P hosting) + `localStorage` seat-token persistence for reload-rejoin.
- **Soundtrack track (waiting on operator's model pick):**
  - 3-model offline comparison page (24/24 verified `.m4a` clips across `ACE-Music/ACE-Music-V1-Flash`, `ACE-Step 1.5 XL Turbo` MIT, and `MiniMax-Music3`) rendered locally on RX 9070 XT Vulkan via `0xShug0/audio.cpp` and delivered to Concierge at `<concierge>/artifacts/brimstroke-music-demos/index.html` (weights cached outside repo under `~/.cache/brimstroke-music/`).
  - Once operator picks the winning model: generate full 6 cues (3 seamless loops + 3 stings, ~2.1 MB universal 80 kbps AAC `.m4a`), lazy-fetch in `audio.js` with procedural fallback (SFX unchanged), add model license attribution, purge losing caches.
- **Mobile feasibility assessment (delivered to Concierge; not scheduled yet):**
  - Feasible with no sim/proto/relay rework as landscape-only Play-First (~3 tracks / ~14–22 eng days after U2); recommended free 2-min real-phone smoke check on `https://brimstroke.fly.dev` as Step 0.

---

## 2. Active Team Roster

| Role | Agent ID | Provider / Model | Effort | Notes |
| :--- | :--- | :--- | :--- | :--- |
| **Concierge** | `30835b7b-da59-470f-b618-5a079c710fbf` | `claude/claude-opus-5-5` | medium | Operator intermediary |
| **Project Lead (Neon)** | `caa75341-bce0-4e83-ab93-03ac2d818ccd` | `antigravity-acp-2/gemini-4-neon` | high | Current lead; `run_command` sandbox broken on host, use Paseo terminals or `BypassSandbox: true` |
| **Opus PM** | `a9608c84-a1f1-4d9a-87c8-5d72e97a30c1` | `claude/claude-opus-5-5` | high | Compacted `574k → 16k` at 2026-12-11 20:28 PST (`docs/handoff/pm.md` at `a296fa1`) |
| **Fable Technical Designer** | `b08eb958-bded-49d2-ae13-568da6902fff` | `claude/claude-fable-5-2` | high | Architecture, determinism, contracts (`docs/tech-architecture.md`) |
| **Neon Creative Lead** | `ae3cb452-e112-4151-b63d-c40389ae5252` | `antigravity-acp-2/gemini-4-neon-high` | high | Mechanics, art, sound, UI/UX. **Always check `idle` before messaging (ISS-012).** |
| **Music Demo Worker (idle)** | `9caf3fec-1bff-4279-a0de-9e8e9a0ebcd4` | `antigravity-acp-2/gemini-4-neon-high` | high | Built `audio.cpp` Vulkan + rendered 24/24 bake-off demos; idle awaiting operator pick |

---

## 3. Standing Rules & Operator Directives

- **Model routing:** New implementer units go to **`antigravity-acp-2/gemini-4-neon-*`** (`modeId: "auto"`, `features: { auto_accept: true }`, verify `runtimeInfo.model`, `BypassSandbox: true` for shell/nix/cargo due to broken Antigravity sandbox on host, `Co-Authored-By: Gemini 4 Neon <noreply@google.com>`). Always check `idle` before messaging any Antigravity session (ISS-012).
- **Product principles (`AGENTS.md` Rule 11):**
  1. **Build features first, then work out how to present them simply** (simplifying presentation follows feature work and never holds features back).
  2. **Depth is intuitive and optional** (new players pick it up and have fun right away; creative players can go deep).
- **Fly.io deploy rules:** Standing operator GO for `brimstroke` only (`<org>` via `--org`, `$TOKEN_PATH` by path only, never print/embed values, never use user-wide login, never touch other apps). Standalone scale-to-zero app (`min_machines_running = 0`, no `gs-*` integration). Pre-deploy app-scoped `flyctl machine start` approved by Concierge for H1 live handoffs; builds run `--local-only` (app-pinned token cannot use org Depot).
- **Storage hygiene:** Keep heavy build caches and model weights under `~/.cache/` (avoid filling the repo disk partition).
- **Autonomy:** Do not block on low-stakes choices. Escalate only one-way doors, money, or security behaviour.

---

## 4. Next Milestones

1. **Merge Wave PI1-A:** Neon visual GO on `U1` → merge `U1` → merge `M1` & `C4` back-to-back (`SIM_VERSION 11`, `PROTO_VERSION 3`, single replay corpus re-record).
2. **Execute & merge Wave PI1-B:** `U2` UI Simplification Pass + real browser clipboard & `localStorage` seat-token rejoin unit (Neon visual GO + Suites A–F + Playwright).
3. **Sync & Deploy #4:** `gitleaks` scan + fast-forward push `main` to `origin` + deploy #4 to `https://brimstroke.fly.dev` + QA4 playtest round.
4. **Soundtrack integration** (once operator picks a model from the demos): master 6 cues (80 kbps AAC `.m4a`), lazy-fetch in `audio.js`, add license attribution, purge unused weights, deploy.
5. **Mobile landscape Play-First** (only if operator green-lights after real-phone smoke test + U2).

---

## 5. Key Documents

- `AGENTS.md`
- `docs/status.md`
- `docs/handoff/pm.md`
- `docs/handoff/playtest-iter-1.md`
- `docs/deploy/fly-spike-results.md`
- `docs/deploy-conventions.md`
- `docs/tech-architecture.md`
- `docs/creative-design.md`
- `docs/ui-and-audio-spec.md`
