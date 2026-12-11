# Project Lead Handoff: Brimstroke (`spellpaint`)

**Updated:** 2026-12-11 15:21 PST  
**Current Lead:** `caa75341-bce0-4e83-ab93-03ac2d818ccd` (`antigravity-acp-2/gemini-4-neon`, high effort)  
**Previous Leads:** `1bfbada4-3f1c-4dd5-9aaf-6aa8f8972d60` (pruned), `bf3013a0-531e-4543-ae4f-c30d00a7ef24` (retired with account 1)  
**Repo:** `/storage/projects/spellpaint` (local-only git, no remotes/pushes)

---

## 1. Current Phase & State (2026-12-11)

- **`main` at `08b04a3`** (plus this handoff/AGENTS update):
  - **Wave 1 & 2, Integration 1, E2, T1, P1, QA1, P2a/P2b, QA2, P3a/P3b/P3c** are all merged (`SIM_VERSION = 10`).
  - Browser UI-Walk Suites A–F + real Quick Duel pass (`321/321` IDs, `0` layout findings, `0` console errors).
  - `docs/deploy/gate-request.md` is prepared (T1, `72d516b`) and verified locally with Docker (`scripts/stage-deploy.sh --smoke`). **Zero Fly.io commands have been run.**
  - Note on `:8090` preview server: stopped across reboot (`uptime` ~12h); `/storage/projects/spellpaint-play` holds the previous `c321717` build (needs `--cargo-profile web` rebuild once Integration 2 merges, or sooner if needed).
  - Note on wasm size: the `44.8 MB` observation on `c321717` was because the preview was built with plain `trunk build --release` instead of `trunk build --release --cargo-profile web` (T1's profile produced `26 MB raw / 4.5 MB br`). PM will verify `--cargo-profile web` on Integration 2.
- **Active work — Integration 2 (resuming after Claude weekly limit reset):**
  - **I2a** (`a595fcd5-2c24-45cd-a380-f9fe2833061a`, `../spellpaint-p1`, branch `i2a-relay-rooms`): Client online relay rooms via `WsWeb` (create/join/lobby/match/reconnect), real-relay Suite B, two-page e2e. Stopped while writing `crates/client/src/relay_link.rs`.
  - **I2b** (`4999779f-1aa3-48b1-b51c-09225c15f697`, `../spellpaint-i2b`, branch `i2b-p2p-webrtc`): Phase 1 `net::RtcWeb` + browser P2P host (copy-paste signaling, star), two-page proof; Phase 2 client wiring after I2a merges. Contract commit (`web-sys` WebRTC features) already cherry-picked onto `main` (`62543f5`). Stopped while writing `crates/net/src/signal.rs`.
  - **I2c** (`37b0365c-a5f9-4d51-8f17-5d46c8694f10`, `../spellpaint-i2c`, branch `i2c-sp-join`): `LlmHarness` claim token, `sp join` seat over the relay, relay e2e with reconnect + load flake fix, local Docker relay test. Stopped mid-edit on `crates/proto/{src/lib.rs,src/room.rs,tests/netcode.rs}` (pending contract commit + Fable review).

---

## 2. Active Team Roster

| Role | Agent ID | Provider / Model | Effort | Notes |
| :--- | :--- | :--- | :--- | :--- |
| **Concierge** | `30835b7b-da59-470f-b618-5a079c710fbf` | `claude/claude-opus-5-5` | medium | Operator intermediary; takes `docs/deploy/gate-request.md` once Integration 2 merges and lead approves |
| **Project Lead (Neon)** | `caa75341-bce0-4e83-ab93-03ac2d818ccd` | `antigravity-acp-2/gemini-4-neon` | high | Current lead; `run_command` sandbox hits `connection reset by peer`, use Paseo terminals (`create_terminal`) |
| **Opus PM** | `a9608c84-a1f1-4d9a-87c8-5d72e97a30c1` | `claude/claude-opus-5-5` | high | Owns sequencing, merges, contract cherry-picks, worktrees (`docs/handoff/pm.md`); resumes on prompt |
| **Fable Technical Designer** | `b08eb958-bded-49d2-ae13-568da6902fff` | `claude/claude-fable-5-2` | high | Architecture & contract semantics (`docs/tech-architecture.md`); resumes on prompt |
| **Neon Creative Lead** | `ae3cb452-e112-4151-b63d-c40389ae5252` | `antigravity-acp-2/gemini-4-neon-high` | high | Mechanics, art, sound, UI/UX (`docs/creative-design.md`, `docs/ui-and-audio-spec.md`). **Closed; may be pruned — check/relaunch from docs when creative/UI review is needed. Always check `idle` before messaging (ISS-012).** |
| **I2a Implementer** | `a595fcd5-2c24-45cd-a380-f9fe2833061a` | `claude/claude-opus-5-5` | medium | `../spellpaint-p1` (`i2a-relay-rooms`) |
| **I2b Implementer** | `4999779f-1aa3-48b1-b51c-09225c15f697` | `claude/claude-opus-5-5` | medium | `../spellpaint-i2b` (`i2b-p2p-webrtc`) |
| **I2c Implementer** | `37b0365c-a5f9-4d51-8f17-5d46c8694f10` | `claude/claude-opus-5-5` | medium | `../spellpaint-i2c` (`i2c-sp-join`) |

---

## 3. Standing Rules, Operator Decisions & Deploy Gate

- **Concept & defaults:** Free turn-based 2D browser PvP party sandbox ("occult noir *Noita*" + *Worms* + *Arcanists*). Title **Brimstroke**; Quick Play 1v1 120 HP; `HexOoze` = 1-turn Cursed Toad; mid-combat element painting via spell modules; minimal functional Phase 1 World Canvas + Pixel Wardrobe.
- **Confirmed one-way door (D1 / O1):** Deterministic lockstep with integer-only `sim` (`x86_64 == wasm32-wasip1`, `SIM_VERSION` bumped on sim behavior change).
- **Networking:** Scale-to-zero Fly.io WebSocket relay (`fly-replay` affinity, no shared store) as primary; WebRTC P2P star fallback (copy-paste signaling, public STUN).
- **Spawning rules:** Follow `/home/intendednull/concierge/guidelines/spawning.md`. Launch Antigravity models only via `antigravity-acp-2/...` and verify `runtimeInfo.model`. Always check Antigravity is `idle` before messaging (ISS-012). Before archiving any agent, check for child sessions (archiving cascades).
- **Git:** Local commits only, no `git push`, no remotes. Credit the model that wrote the commit (`Co-Authored-By: ...`).
- **Fly.io deploy gate (`docs/deploy-conventions.md`):**
  - **Zero `fly`/`flyctl` commands** until Integration 2 has merged, the lead confirms `docs/deploy/gate-request.md` is ready to Concierge (`30835b7b`), and Concierge relays the operator's explicit OK + org/app/scoped `TOKEN_PATH`.
  - Parameterize org/app/token path; region `sjc`; scale to zero; hands-off all other apps and `intendednull-sprites-2`.
- **Autonomy:** Do not block on low-stakes choices. Stop only for one-way doors, money, or security behaviour.
- **Concierge notes:** `/home/intendednull/concierge/notes/YYYY-MM-DD-<slug>.md`.

---

## 4. Next Milestones

1. **Complete & merge Integration 2 (`I2a`, `I2b` phase 1+2, `I2c`):**
   - Online relay rooms in client (`WsWeb`), real-relay Suite B, two-page e2e.
   - P2P WebRTC fallback (`net::RtcWeb` + browser host + client wiring after I2a merges).
   - `LlmHarness` claim token (`proto` contract reviewed by Fable) + `sp join` over relay + relay e2e + local Docker relay check.
2. **Verify deploy package & preview:**
   - Rebuild release wasm with `--cargo-profile web`, verify size (`~26 MB raw / ~4.5 MB br`), re-run `scripts/stage-deploy.sh --smoke` on merged Integration 2 `main`, update `docs/deploy/gate-request.md` if any deploy detail or measurement changed, and refresh `:8090` preview server.
   - Run full UI-Walk A–F + real-relay Suite B + Neon visual/UX sign-off on online/P2P screens.
3. **Trigger Fly deploy gate:** Report merged Integration 2 + verified `docs/deploy/gate-request.md` to Concierge (`30835b7b`) for operator approval.
4. **Post-gate Fly spike & first deploy** (only after operator OK): Verify `fly-replay` on WS upgrade, `/healthz` vs `auto_stop`, live WS load, 6PN sibling discovery, `kill_timeout` draining.

---

## 5. Key Documents

- [AGENTS.md](file:///storage/projects/spellpaint/AGENTS.md) (`CLAUDE.md` / `GEMINI.md` symlinks)
- [docs/status.md](file:///storage/projects/spellpaint/docs/status.md)
- [docs/handoff/pm.md](file:///storage/projects/spellpaint/docs/handoff/pm.md)
- [docs/deploy-conventions.md](file:///storage/projects/spellpaint/docs/deploy-conventions.md)
- [docs/deploy/gate-request.md](file:///storage/projects/spellpaint/docs/deploy/gate-request.md)
- [docs/tech-architecture.md](file:///storage/projects/spellpaint/docs/tech-architecture.md)
- [docs/creative-design.md](file:///storage/projects/spellpaint/docs/creative-design.md)
- [docs/ui-and-audio-spec.md](file:///storage/projects/spellpaint/docs/ui-and-audio-spec.md)
