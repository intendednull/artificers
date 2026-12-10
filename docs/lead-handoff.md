# Project Lead Handoff: Brimstroke (`spellpaint`)

**Written:** 2026-12-10  
**Outgoing Lead:** `bf3013a0-531e-4543-ae4f-c30d00a7ef24` (`antigravity-acp`, `gemini-4-hydrogen`, high effort — retiring with Antigravity account 1)  
**Incoming Lead:** New Spellpaint lead on Gemini 4 Neon (`antigravity-acp-2`)  
**Repo:** `/storage/projects/spellpaint` (branch `main` at `c624718` before this handoff commit; local-only git, no remotes/pushes)

---

## 1. Action Items on Takeover (Do First)

1. Have **Opus PM** (`a9608c84-a1f1-4d9a-87c8-5d72e97a30c1`) update the **Project lead** agent ID in `AGENTS.md` (`CLAUDE.md`/`GEMINI.md` are symlinks to it) on `main`.
2. Introduce your new agent ID to:
   - **Opus PM** (`a9608c84-a1f1-4d9a-87c8-5d72e97a30c1`)
   - **Fable Technical Designer** (`b08eb958-bded-49d2-ae13-568da6902fff`)
   - **Neon Creative Lead** (`d782bc32-3567-4e12-991a-37d6e0623058`) — **always check `get_agent_status` is `idle` before calling `send_agent_prompt` on Antigravity ACP sessions (ISS-012)**.
   - **Concierge** (`30835b7b-da59-470f-b618-5a079c710fbf`)
3. Note on `bf3013a0` environment: `run_command` failed in `bf3013a0` with a sandbox socket error (`connection reset by peer`), while Paseo terminals (`create_terminal`) and all spawned Opus/Fable/Neon agents execute commands normally.

---

## 2. Operator Decisions, Constraints & Open Questions

### Product & Creative Direction
- **Game concept:** Free, turn-based 2D browser PvP party sandbox inspired by ***Noita*** (lead inspiration: dangerous, reactive falling-sand environment), ***Worms***, and ***Arcanists***.
- **Turn structure (Option B + Noita):** Move/aim/cast turn + short live retreat window while blasts and chain reactions play out in the continuous pixel world (`TURN_INTRO` → `ACTION_PHASE` → 3s `RETREAT_PHASE` → `CHAOS_RESOLUTION` [capped at 8s] → `TURN_RESOLVE` + Sudden Death calamities from Round 8).
- **Spell creation (Option A + Hybrid):** Noita-style modular wand/rune assembly with pre-assembled starter spellbooks for new players, plus hybrid mid-combat element painting via dedicated spell modules (`Material Brush`, `Material Trail`, `Painter's Bridge`).
- **Aesthetic, Sound, Pixel Look & UI:** **"Occult noir *Noita*"** — **Neon has 100% creative ownership** over fun mechanics, pixel art/shader look, procedural WebAudio sound design, and UI/UX.
- **UGC:** Players paint levels out of physical materials and paint pixel-art characters/cosmetics, sharing via PNGs/share codes/relayed blobs (no accounts, database, ranked ladder, or hosted gallery in v1).

### Technical & QA Mandates
- **Stack:** Rust + **Bevy 0.20.1** (WebGL2-only, `bevy_ui`, `Msaa::Off`, two-stage cell-resolution blit) targeting Browser (WASM) + native headless; `sim` is pure deterministic Rust with zero Bevy dependencies; toolchain pinned via `rust-overlay` (`1.97.1`) in `flake.nix`.
- **One-way door confirmed (D1 / O1):** **Deterministic lockstep with an integer-only `sim`** (confirmed by outgoing lead 2026-12-10). Only inputs travel; relay is a non-simulating sequencer (`RoomCore`); cross-target determinism (`x86_64` == `wasm32-wasip1` under `wasmtime`, `INV-2`) enforced by Clippy lints and CI.
- **Networking:**
  - **Primary:** Super-light, horizontally scalable, scale-to-zero WebSocket relay on **Fly.io** (`fly-replay` room affinity across Machines, no shared store).
  - **Fallback:** **WebRTC P2P mode** (star topology, copy-paste invite codes, public STUN, no TURN) so the game stays playable even without servers.
- **First-class LLM playability:** Structured observations + actions (`crates/agent`, `crates/harness` `sp` CLI/JSON-RPC, browser `window` bridge) so multiple LLM models can play full matches for automated QA.
- **Full UI-walking QA:** Exhaustive `UiQaId` semantic map (`docs/ui-and-audio-spec.md`) + `window.__brimstroke_ui` browser bridge; **Suites A–F** JSON scripts run by both headless walker and Playwright browser walker, plus random crawler and 10 UI invariants (`docs/tech-architecture.md` §10).
- **Model routing preference:** Fable for technical design, **Opus (`claude-opus-5-5`, `medium` effort)** for core physics/mechanical computation, **Opus PM (`high` effort)** for long-horizon execution, and **Neon** for creative/art/sound/UI (preferring Neon where appropriate).

### Autonomy & Deploy Rules
- **Autonomy:** Operator asked to stay out of the loop for now; treat provisional defaults as active and iterate straight to a **verified playable browser prototype** so the operator can playtest and give hands-on feedback.
- **Provisional creative defaults in force:** Title **Brimstroke**, Quick Play default **1v1 120 HP**, `HexOoze` = **1-turn Cursed Toad**, mid-combat painting via dedicated spell modules, and minimal-but-functional Phase 1 World Canvas + Pixel Wardrobe editors so Suites D/E pass.
- **Git rules:** Local commits on `main` only (parallel implementers work in separate worktrees `../spellpaint-<task>`, PM merges sequentially). **No `git push`, no remotes.** Credit each commit accurately to the model that wrote it (`Co-Authored-By: ...`).
- **Fly.io deploy gate (`docs/deploy-conventions.md`):**
  - Parameterize Fly org & app names via env/args (never hardcode `personal` — operator creates a dedicated project org).
  - Region `sjc`; scale to zero (`auto_stop_machines = "stop"`, `auto_start_machines = true`, `min_machines_running = 0`); domain `<app>.fly.dev`.
  - Credentials via `TOKEN_PATH` file (`FLY_API_TOKEN="$(cat "$TOKEN_PATH")"`); never use user-wide `flyctl` login; never embed tokens; hands-off all other apps and `intendednull-sprites-2`.
  - **NO `fly apps create`, `fly launch`, or `fly deploy`** until built & verified locally, and Concierge (`30835b7b`) receives: (1) app layout (1 app or 2), (2) `fly.toml`, (3) `Dockerfile`, (4) verification evidence, (5) expected idle footprint — and the operator approves the first deploy.

### Open Questions / Upcoming Decisions (Non-Blocking for Integration 1)
1. **Before first Fly deploy (Integration 2 / Fly gate):** Operator must create/name the dedicated Fly org, app name, provide scoped `TOKEN_PATH` via Concierge, and approve the first deploy; plus F2's `fly-replay` WebSocket upgrade spike (`409` + `fly-replay` on WS upgrade and `/healthz` auto-stop interaction) and adding `x86_64-unknown-linux-musl` + `wss://` TLS (`tokio-tungstenite`) on `main`.
2. **Static client mirror (Tech §9 O4):** Relay serves the WASM client at launch; operator can later choose a free static host mirror if desired so P2P outlives the relay.
3. **Post-prototype operator playtest review:** Confirm final game title (`Brimstroke`), 1v1 vs. squads default, Cursed Toad tone, acid damage feel (`4 HP/s`), and Gallows Bridges inner-spire crate placement (`docs/status.md` Backlog).
4. **Remaining backlog items in `docs/status.md`:** `ui-and-audio-spec.md` §3.1 prose `UiQaId` typos (`hud.badge.stain`/`slot.forge.wand.0`), D1 P2P modal actions/effects, F2 resolve-failure desync notification, A3 Phase-2 follow-ups (tombstones, remaining calamities, Polymorph/Shocked/Choking/Slimed).

---

## 3. Team Roster & Live State (Verified 2026-12-10 ~07:20 PST)

### Leadership & Design
| Role / Title | Agent ID | Provider / Model | Effort | Status & Current State |
| :--- | :--- | :--- | :--- | :--- |
| **Concierge** | `30835b7b-da59-470f-b618-5a079c710fbf` | `claude/claude-opus-5-5` | medium | Active intermediary; owns Fly.io deploy handoff to operator |
| **Opus Project Manager** | `a9608c84-a1f1-4d9a-87c8-5d72e97a30c1` | `claude/claude-opus-5-5` | high | **`idle`** — just landed `c624718` (`C3` render contract) on `main` and approved render-only hitstop; waiting on `C3`, `D2`, `E1`, `G2` to finish for Integration 1 |
| **Fable Technical Designer** | `b08eb958-bded-49d2-ae13-568da6902fff` | `claude/claude-fable-5-2` | high | **`idle`** — authored `docs/tech-architecture.md` v1.1 + §2.8 screen blit & §11.2 `inline_js` WebAudio update (`9298058`); on call for contract/architecture rulings |
| **Neon Creative Lead (active)** | `d782bc32-3567-4e12-991a-37d6e0623058` | `antigravity-acp-2/gemini-4-neon` | high | **`idle`** — gave **STRONG GO** on `C2` screenshots, sent `C3` P0–P2 art/juice + wizard sprite spec; **waiting on `D2` UI screenshots, `C3` lighting/effects preview, and Integration 1 fun/tuning review** |

### Currently Running Implementers (Wave 2)
| Unit | Agent ID | Provider / Model | Worktree / Branch | Status & Current Activity |
| :--- | :--- | :--- | :--- | :--- |
| **C3 light, atmosphere + juice** | `819f68db-3654-4179-b5db-6d3a2c2352bc` | `claude/claude-opus-5-5` | `../spellpaint-c3` / `c3-light-juice` | **`running`** — editing `crates/client/src/palette.rs` & implementing Neon's C3 P0–P2 lighting/rain/juice/wizard sprites after PM landed `c624718` |
| **D2 `bevy_ui` view + theme + browser bridge/walker** | `a7715d3e-000e-44e4-b806-21a5f5e50fd0` | `claude/claude-opus-5-5` | `../spellpaint-d2` / `d2-ui-view` | **`running`** — running Playwright browser UI-walker (`scripts/ui-walk.mjs` against `tests/ui/suite_*.json`) and capturing UI screenshots for Neon |
| **E1 agent observations + bots** | `009eeb62-6992-4c5a-85e4-91913d731845` | `claude/claude-opus-5-5` | `../spellpaint-e1` / `e1-agent` | **`running`** — initial E1 already merged (`c4f0ac2`); fixing `seat-0-never-casts` bot bug + regression test in `crates/harness/tests/bots.rs` |
| **G2 WebAudio backend** | `2c772648-9d17-443a-a4eb-91b2cfb4b760` | `claude/claude-opus-5-5` | `../spellpaint-g2` / `g2-webaudio` | **`running`** — wrapping up footstep-by-material unit test in `crates/client/src/audio.rs` (`< 200 KB` budget), handoff doc, and 6-job CI |

### Idle / Completed / Retired Agents (Reference)
- **Standby (`idle`, worktrees already merged & cleaned):**
  - `7c56c54c-2b8e-405b-aeb1-786f7a26ebe5` (`A3` spell compiler + statuses, merged `272baf7`) — on standby for `E1`/`C3` preview/spell questions.
  - `48e2c6b2-9c13-4a23-a9e7-4c2979088300` (`C1` render spike `45adfbd`, `C2` world pass `679184b`).
  - `64f907db-bd91-49c9-be12-8ddc747c9a02` (`B2` UGC codecs + starter maps).
  - `6d39ab06-4c2b-4a12-b5e1-a01eba6f4ff2` (`F2` session + WebSocket + relay).
  - `1d25b8d5-3913-45f1-97d6-f39b0868d365` (`A2` wizards + turn machine).
  - `752fcbb9-84b3-43f7-884e-85173903bb0b` (`B1` content + RON data `2a67994`).
- **Closed / Retired:**
  - `59b39413-2a73-4da6-ba22-822cb5ca059c` (`U0` scaffold `a04417d`), `55340b0a-0011-444b-bdf5-39ee8d3be1ef` (`A1` sim/CA `24e70f5`), `f16168fa-5015-4e61-86b2-06a5164d974d` (`D1` UI model `e1ba6d9`), `2d592e33-af78-4955-a2cb-56f090bfa0ee` (`F1` netcode `cc551d4`), `66344590-b53f-4948-bccc-7850b049604b` (original Neon design session, replaced by `d782bc32`), and `bf3013a0-531e-4543-ae4f-c30d00a7ef24` (this retiring lead session).

---

## 4. Current Phase, Next Steps & Pending Waits

- **Current Phase:** **Late Wave 2**, entering **Integration 1** (first playable local browser duel).
- **Merged on `main` (`c624718`):** `U0`, `A1`, `B1`, `F1`, `G1`, `C1`, `C2`, `D1`, `A2`, `F2`, `B2`, `G1b`, `E1` (initial), `A3`, and `C3` render contract (`c624718`).
- **Pending waits right now:** Waiting on `C3`, `D2`, `E1` (bot fix), and `G2` to finish and report to Opus PM (`a9608c84`). No worktree cleanup or manual intervention needed until they report.
- **Immediate next steps (PM-driven):**
  1. Merge `D2`, `C3`, `E1` fix, and `G2` sequentially into `main`.
  2. Have **Neon (`d782bc32`)** visually inspect `D2` UI-walk screenshots and `C3` occult-noir lighting/rain/juice screenshots, and sign off on audio/feel.
  3. **Integration 1:** Assemble the local playable browser duel (hot-seat + bot, real HUD/menus, WebAudio, minimal World Canvas & Pixel Wardrobe) and verify Suite F + UI-Walk Suites A–F.
  4. **Integration 2:** Add `x86_64-unknown-linux-musl` + `wss://` TLS, integrate online relay rooms + P2P WebRTC fallback + `sp join` LLM seat, run Fly `fly-replay` WebSocket spike, and submit the Fly deploy package to Concierge (`30835b7b`) for operator approval.
  5. **QA Gate:** Full UI-Walk A–F (headless + Playwright browser), multi-model LLM batch playtest (`sp batch`), Neon fun sign-off → notify the operator with the playable build.

---

## 5. Key Documents & Paths

- [AGENTS.md](file:///storage/projects/spellpaint/AGENTS.md) (`CLAUDE.md` & `GEMINI.md` are symlinks) — Shared project rules, roster IDs, crate constraints, commit conventions.
- [docs/tech-architecture.md](file:///storage/projects/spellpaint/docs/tech-architecture.md) — Fable's v1.1 engineering spec (crates, determinism rules, Fly relay, WebRTC fallback, LLM harness, UI-walking QA, Nix flake, build order).
- [docs/creative-design.md](file:///storage/projects/spellpaint/docs/creative-design.md) — Neon's v1.1 mechanics spec (turn loop, 28 materials, reaction matrix, modular spellbooks, level/character UGC, Phase 1 vertical slice).
- [docs/ui-and-audio-spec.md](file:///storage/projects/spellpaint/docs/ui-and-audio-spec.md) — Neon's Occult Noir *Noita* art direction, procedural WebAudio spec, `UiQaId` semantic map, and UI-Walk Suites A–F.
- [docs/deploy-conventions.md](file:///storage/projects/spellpaint/docs/deploy-conventions.md) — Concierge's Fly.io rules, deploy gate, and commit credit rules.
- [docs/status.md](file:///storage/projects/spellpaint/docs/status.md) — PM-maintained live roster, merged commits, plan table, and backlog.
- [docs/handoff/](file:///storage/projects/spellpaint/docs/handoff/) — Track handoff notes (`a1-sim-ca.md`, `a2-wizards-turns.md`, `a3-spells.md`, `b1-content.md`, `b2-ugc-codecs.md`, `c2-world-pass.md`, `d1-ui-model.md`, `e1-agent.md`, `f1-netcode.md`, `f2-transport-relay.md`).
