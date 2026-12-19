# Artificers Lead Handover (2026-12-14)

> Historical record. Preview hostnames use reserved example domains.

Handover from Gemini 4 Neon (`86bb9575-e011-456a-8a42-4cf90b4e4c74`) to GPT-6.3 Astra (`21870d87-55be-4944-a255-ec47b428dd7d`).
At handover, `main` was at `2c21b15` (**LIVE & verified** at `https://preview-two.example`, `SIM_VERSION = 17`, `PROTO_VERSION = 6`).
Deploy policy from operator via Concierge: **"deploy at will"** (gaming mode is over; PM deploys each gated batch as it lands).

---

## 1. Unit Status Matrix

### Done, Merged to `main`, Deployed & Verified Live (Worktrees & Target Dirs Pruned)
All Phase 1 items and 9 of 11 Phase 2 items (plus 2 operator bug reports + 3 separate Opus perf/wardrobe branches) were live on `preview-two.example`:

| Unit | Landed in `main` | Scope / Notes |
| :--- | :--- | :--- |
| **Phase 1 — `Fix-MobilePaint`** | `b2281ab` | P0-1 mobile touch paint release-over-UI-only cancel + P1-1/2/3 deadzone, narrow joystick, compact ink gauge |
| **Phase 1 — `Party-1-Hardening`** | `d802aa6` | Fable security follow-ups: IPv4 16/96 caps, M1 revive gate before `find_other`, L1 `/56` auth-failure isolation, `fx_a`–`fx_d` tests (**Fable PASS**) |
| **Phase 1 — `Party-2`** | `0f90eed` | Party UI + invite-link switch best-effort `Leave` (`secret: None`, non-blocking), N1 `lost()` reset, N2 `known-issues.md`, N3 handoff rationale (**Fable FULL PASS**; external-room auto-announce stays in `docs/status.md` backlog per final PM/Lead ruling) |
| **Phase 2 — `Maps-Terrain-3`** (incl. `-2`) | `d802aa6` | 5 new arenas (10 total bundled maps), SIM 16 `obsidian_spire` Turn-1 shot alignment |
| **Phase 2 — `Bot-Terrain-1`** | `36cd871` | Terrain-aware tactical bot (`crates/agent/**`) |
| **Phase 2 — `Fix-TooltipLP`** | `36cd871` | Mobile long-press tooltip + `keywords.rs` refresh |
| **Phase 2 — `TF-Sim-Polish` + `tf17-bot-fix`** | `0f90eed` | **SIM 17** bump + Ranks 1–7 + **Rank 8 operator bug** (rope & background movement pass-through + fuel-free Up-hold climb) + 3 re-recorded golden replays + `Bot-Terrain-1` SIM 17 alignment |
| **Phase 2 — `Fix-ReconnectCatchup`** | `33c7a69` | Mid-match reconnect / catch-up polish |
| **Opus Perf — `fix-perf-cache`** | `33c7a69` | Owned by Opus perf (`760c145c`) |
| **Phase 2 — `Fix-CanvasPhysics`** | `51b9482` | World Canvas physics + **operator bug: live continuous drag-paint with single-stroke Undo** across World Canvas, Pixel Wardrobe, and Anvil Item Painter |
| **Opus Perf — `fix-ui-perf`** | `51b9482` | Glyph atlas prewarm (owned by Opus perf `760c145c`) |
| **Opus UI — `wardrobe-preview`** | `51b9482` | Operator-requested full assembled character preview in Pixel Wardrobe (owned by Opus UI `452d3d05`) |
| **Phase 2 — `Fix-JoinE2E-Flake` (v1)** | `51b9482` | First attempt on `scripted_llm_vs_bot_with_reconnect_by_token` (`--hp 500`, vault aim) — see `Fix-JoinE2E-v2` below |
| **Phase 2 — `Fix-P2P-Polish`** | `aaca92e` | P2P rematch guard/polish + deterministic-clock fix for flaky `play::tests::hud_spell_cooldowns_reflect_local_seat_not_active_opponent` (10/10 stress) |
| **Phase 2 — `Fix-MobileTouch`** | `2c21b15` | Touch scroll, slider scrub, kb-bar tap, share modal overflow, HUD ergonomics, desktop mouse-wheel scroll views + `ui-walk.mjs` ordering fix (`a3f7f2a`) |

### With PM (Gating Now)
- **`int-b3p` (`e1cbeb4`)** on Sprite job `pm-gate-b3p-043751` — stacks 3 Opus perf (`760c145c`) branches onto `main 2c21b15`:
  1. `perf-bot-sim-borrow` (`612b81f` — borrow lockstep sim for bot-seat inputs instead of cloning every tick; `int-b3o` hit only the `join_e2e` flake so PM rolled it into `int-b3p`)
  2. `fix-wasm-memory` (`03a6048` — replaces ~2,800 pooled juice sprites with one batched `Mesh2d` per effect layer in `juice.rs`, `sprites.rs`, new `quad_batch.rs`)
  3. `perf-inspect` (`7a7d999` — in-game playtest perf inspector `F9` / `?perf=1`, hitch capture, `FxLoad` in `juice.rs`, copy/save report)

### In Flight (3 Neon Workers — Completing & Handing to PM, Relayed to Astra)
No new workers will be launched by Neon; these 3 were already running prior to handover:
1. **`Fix-TrialPaint`** (`b8af6b12-7952-4e37-a35d-b9bbee33576e`, branch `fix-trial-paint` @ `4052d71`, Sprite job `trial-paint-r2`):
   - Already passed full CI + desktop/mobile walks + `qa-seat-smoke` at `6b10609` (including folded-in 4-line `Net::step_sandbox` `human.stroke.take()` fix for Trial Lab freehand paint spells).
   - Currently finishing its `2c21b15` re-merge gate (`WorldInputContext` `SystemParam` bundle in `ui_view/input.rs` to stay under Bevy's 16-param cap alongside `Fix-MobileTouch`, plus `lobby.rs` resolution with `Fix-P2P-Polish`).
2. **`Fix-A11yFocus`** (`50baeea3-a7ef-41e4-b555-0603950f88be`, branch `fix-a11y-focus` @ `b1e321e`, Sprite job `a11y-focus-gate`):
   - Final Phase 2 fix branch: wires all 8 Settings -> Visuals & Accessibility controls into live runtime + `artificers.visuals.v1` persistence, keyboard-only Tab/Shift+Tab/Enter/Arrow focus nav & focus ring, two-way keybind swap, slider scrub & `0`-segment fix.
   - Already merged **`int-b3p` (`e1cbeb4`)** cleanly (resolving `juice.rs` batched `Mesh2d`/`FxLoad` and `sprites.rs`) and is running its full `debug=0` Sprite gate (`ci.sh` + desktop/mobile walks). Note: shares `ui_view/input.rs` and `ui_view/view.rs` with `Fix-TrialPaint`, so whichever lands second will need a small final merge on those 2 files.
3. **`Fix-JoinE2E-v2`** (`411ba3da-e416-4ef8-8b9b-8bfe3058ce4b`, branch `fix-join-e2e-v2` off `2c21b15`, Sprite job `join-e2e-s1`):
   - PM reported `harness::join_e2e::scripted_llm_vs_bot_with_reconnect_by_token` still failed ~20–30% on `int-b3o` (`played == 2` at `join_e2e.rs:384` even though `restarted == true` and `assert_agree` passed).
   - Worker is reproducing with full outcome/transcript/relay diagnostics, fixing the real root cause, and proving **30/30 on two independent headless Sprites** (60/60 total) + `CI_HEADLESS=1 scripts/ci.sh`.

---

## 2. Remaining Phase 3 Queue (9 Branches — High UI/Client Overlap)

These branches share `crates/client/src/ui_view/{core,input,layout,mod,view}.rs` and `crates/ui/src/model/mod.rs`, so the prior plan was to rebase & gate them **sequentially, smallest first** (Astra decides the new priority/order):

1. **`Prof-1`** — branch `prof1-storage` (`e761e48`): Browser `localStorage`/IndexedDB persistence adapter (`Storage`), `.artificers` portable profile export/import (Merge/Replace/Cancel), fixing `MemStorage` reload data loss. Touches `main.rs`, `sprites.rs`, `storage.rs`, `ui_view/{canvas,core}.rs`, `ui/src/{docs,model/mod}.rs`.
2. **`Share-1`** — branch `share1-deeplinks` (`dc4e6ce`): Shareable URL deep-links (`?book`/`?map`/`?skin`/`?room`), inline share bundles, non-destructive import modal & library browser. Touches `deeplink.rs`, `main.rs`, `p2p_link.rs`, `shell.rs`, `ui_view/core.rs`, `ui/src/{docs,shell,model/{canvas,forge,lobby,mod,wardrobe}}.rs`.
3. **`Replay-2`** — branch `replay2-viewer` (`b8bda7e`): In-client replay viewer, playback controls, cast/inspect log UI, mobile/real-match suite coverage. Touches `audio.rs`, `game.rs`, `main.rs`, `play.rs`, `replay.rs`, `ui_view/{core,layout,mod,replay,view}.rs`, `ui/src/{ids,lib,shell,model/{mod,replay}}.rs`, UI suites.
4. **`UX-1`** — branch `ux1-hud-aim` (`4726353`): Match HUD & aim polish (aim meter, joystick refinement, juice/sprite hooks, HUD ids/layout). Touches `input.rs`, `juice.rs`, `pointer.rs`, `sprites.rs`, `ui_view/{aim_meter,core,input,joystick,layout,mod,view}.rs`, `ui/src/{ids,model/{hud,mod}}.rs`, `ui-walk.mjs`, Suites F/G. (Watch `juice.rs`/`sprites.rs` against `int-b3p`.)
5. **`UX-2`** — branch `ux2-spellcraft` (`04fcd08`): Spellcraft/Forge UI overhaul & live testbox polish. Touches `ui_view/{core,input,layout,mod,testbox,view}.rs`, `ui/src/model/forge.rs`.
6. **`UX-3`** — branch `ux3-screens` (`154958e`): Title/Lobby/Canvas/Wardrobe screen polish & compact mobile lobby layout across scripts and Suites A–G. Touches `play.rs`, `relay_e2e.rs`, `shell.rs`, `ui_view/{canvas,core,layout,mod,view}.rs`, `ui/src/{docs,ids,keys,walk,model/{canvas,lobby,mod,wardrobe}}.rs`, E2E scripts & Suites A–G. (**Note:** resolve `wardrobe.rs` carefully to preserve `Wardrobe preview` landed in `51b9482`.)
7. **`Hub-1`** — branch `hub1-lab` (`c2c510f`): Artificer Lab interactive hub level (`content/levels/artificer_lab.ron`, `hub_level.rs`, `client/src/hub.rs`, audio/camera/input/ui_view/model/hub, Suites A/G).
8. **`Items-3`** — branch `items3-vfx` (`129223a`): In-match 16x16 custom item icons, anvil forge animation & rune-driven aura VFX (`anvil.rs`, `juice.rs`, `ui_view/{anvil,mod,view}.rs`, `ui/src/model/{anvil,forge,hud}.rs`, `tests/ui/suite_h_anvil.json`). (Watch `juice.rs` against `int-b3p` batched `Mesh2d`.)
9. **`QA-Harness-1`** — branch `qa-harness1` (`27e7626`): Creator round-trip CI suites (`suite_h/i/j`), audio 5-bus/voice-limit & multi-slot checks, `qa-seat` telemetry, playtest docs. Rebase **last** (after `UX-2`) so Suite H `"Custom 2"` label and Suite I desktop Spellcraft grid align cleanly.

### Notable Open QA / Backlog Follow-Ups Logged During Close-Out
- **UI-2 activated coverage gap (rule 13):** PM flagged that after `Fix-MobileTouch`, desktop UI-2 activated count dropped from 100% to 355/387 (32 actionable IDs from MobileTouch not yet clicked by any walk suite). Small suite-step follow-up (or fold into `QA-Harness-1`).
- **Speculative `Match.stats` rollback on remote concede:** Found during `Fix-TrialPaint`'s `qa-seat-smoke` testing — forfeiting mid-retreat while fire DoT ticks can cause a minor client-side stats divergence (`host env 14` vs `guest env 11`) because `Net::step` accumulates `apply_match_events` during active-seat speculative ticks without rolling `Match.stats` back on remote concede. Logged in `docs/handoff/fix-trial-paint.md` and PM's `docs/status.md` backlog.
- **WASM brotli size ratchet:** Monitor release WASM brotli size with PM after batches; only run `Size-1` if Phase 3 approaches the `6.0 MB` ceiling.

---

## 3. Parked `wip:` Branches (Preserved Locally, Not Pushed)

All 6 were committed locally as `"wip(...): WIP, ungated, parked 2026-12-14"` with stale `target/` dirs pruned:

| Branch | SHA | Approx. % Complete | What Remains |
| :--- | :--- | :--- | :--- |
| `hub2-shared-lab` | `613f867` | ~85% | Code + `docs/handoff/hub2.md` written. Depends on `Hub-1` landing first; needs rebase, full gate, and **mandatory Fable security review** of the `MatchFactory` zlib codec before merge. |
| `nat1-online` | `fae2646` | ~85% | 23 modified + 3 new files + `docs/handoff/nat1.md` (`wss` online native cross-play, clipboard/CLI/window UX). Needs a 2-line `Cargo.toml` contract commit on `main` via PM + rebase + gate. |
| `lives1-sim` | `731eecb` | ~65% | 35 modified + 2 new test files (4-lives + pick-anywhere respawn). Major `SIM_VERSION` / `PROTO_VERSION` / `OBS_VERSION` bump; unreviewed and ungated; needs rebase onto `SIM 17` + golden replay re-record + Fable contract review. |
| `live3-client` | `c2869b9` | ~60% | 17 modified + 2 new files (Live/Real-time mode client). Ungated; depends on prior Live-1/2 + heavy client rebase. |
| `map1-camera` | `834c378` | ~20% | 3 modified files (early Map-1 blast-front camera/action director WIP). Needs design finish + rebase + gate. |
| `prof-feats` | `d350ceb` | ~15% | 2 small ID files stacked on `prof1-storage` (Grimoire Feats scaffold). Depends on `Prof-1`. |

---

## 4. Deferred Units

- **`Fix-WasmMemory`:** **Now DONE** by Opus perf (`760c145c`) as `fix-wasm-memory` (`03a6048`, batched `Mesh2d` effect layers), currently gating in PM's `int-b3p` (`e1cbeb4`). Do not backfill.
- **`Fix-UiTransitionPerf`:** Deferred / not started (`fix-ui-perf` glyph-atlas prewarm already landed in `51b9482`, and `perf-inspect` in `int-b3p` adds live hitch profiling to guide whether more UI transition work is needed).
- **`Size-1`:** Deferred unless WASM brotli size approaches `6.0 MB`.
- **`Party-2` external-room auto-announce:** ("only auto-announce rooms created locally") Explicitly held in `docs/status.md` backlog per final PM/Lead ruling.

---

## 5. On-Disk State & Preserved Artifacts

- **Working trees:** Every worktree under the Paseo worktree root is clean (`git status --short` empty). `/home` has **293 GB free (69% used)**.
- **This file (`docs/lead-handoff.md`):** Written untracked in the main repo checkout so Astra/PM can read and commit it cleanly on a branch/docs commit (per `AGENTS.md` rule 5, only PM commits/merges to `main`).
- **QA burn report backups:** All 21 `/tmp/qa-burn/*/report.md` files (including `wasm-prof-report.md`, `bench-sml-report.md`, `perf-wasm-report.md`, `sim16-mobile-report.md`, `starters-sim16-report.md`, `ux-fullstack-report.md`) were backed up to `$HOME/.cache/artificers-lead/qa-burn-backup/` so they survive `/tmp` cleanup. A Rule-10-scrubbed copy of `wasm-prof-report.md` has not yet been committed to `docs/playtest/` — worth folding in whenever you write the state-of-the-project assessment.
- **Historical worktrees:** All Phase 1 & Phase 2 branches merged during this close-out already had their worktrees and `CARGO_TARGET_DIR`s deleted. Older pre-close-out merged worktrees remain clean on disk and can be pruned at leisure.

---

## 6. Operational Gotchas & Team Roster

### Fly Sprites & Compute
- **Sprites only (`--backend sprite --needs nix`), work in `~/work` on the Sprite (never `/work`):** Machines refused `/work` (`mkdir: /work: Permission denied`) and are fallback-only after a `debug=0` Sprite OOMs (with reason logged to Concierge).
- **Mandatory `debug=0` on every client Sprite gate (Concierge standing rule):** Always export:
  ```bash
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CI_JOBS=4 ARTIFICERS_NO_AUDIO=1
  unset FLY_APP_NAME FLY_MACHINE_ID FLY_PRIVATE_IP
  ```
  Since `Party-2` landed, full debuginfo pushes `mold`/`rust-lld` client test linking past the Sprite's 16 GB RAM cap (OOM thrash). `debug=0` links cleanly with ample headroom.
- **`PUSH_FAILED` > ~20 MB (fly-dispatch #111):** Pushing the full repo (~41 MB because of `web/music/`) fails on both Sprites and Machines. Use a **slim push**: tarball the tree excluding `web/music/`, `.git`, and `target/` (~2–3 MB), push `web/music/` separately in 4 batches of ~5 files, and reassemble on the Sprite. See PM's proven helper `$HOME/.cache/artificers-pm/fly-gate-slim.sh` for the exact pattern.
- **Teardown:** Always run `fly-dispatch --json compute down --backend sprite --job <job>` and confirm `hosts_up: 0` via `fly-dispatch --json compute ls`.

### Host Hardware & Agent Runtime
- **Host DRAM fault (`ISS-013`):** Heavy local `rustc` builds under load hit intermittent crashes. Check `uptime`, keep 1-min load under ~12, nice local builds, and offload heavy full-CI / browser-walk gates to `debug=0` Sprites.
- **Speaker safety (`AGENTS.md` rule 4):** Operator hears the speakers; always launch test browsers with `--mute-audio` and never play audio in Paseo browser tabs.
- **If spawning Gemini Neon (`antigravity-acp-2`) workers:**
  1. Host Antigravity command sandbox fails (`connection reset by peer`); brief Neon workers to pass `BypassSandbox: true` on `run_command` (sanctioned under `auto` + `auto_accept`).
  2. Antigravity ACP sessions are **not woken** when a background `run_command` finishes; Neon workers must stay in-turn polling backgrounded commands (`sleep 8` + status check) and never end a turn waiting on a background job.
- **Publishability (`AGENTS.md` rule 10):** Public repo (`MIT OR Apache-2.0`). Keep tracked files free of absolute local paths, Fly org slugs, private IPs, and secrets; verify `scripts/license-audit.sh --check` on every branch.

### Key Contacts
- **PM (Opus):** `a9608c84-a1f1-4d9a-87c8-5d72e97a30c1` — owns merges to `main`, `Cargo.lock`/contract changes, `gitleaks` + pushes, and `deploy/deploy.sh` deploys.
- **Technical Designer (Fable):** `b08eb958-bded-49d2-ae13-568da6902fff` — architecture/security reviews (`Party-1-Hardening` & `Party-2` both signed off; nothing currently owed).
- **Concierge:** `30835b7b-da59-470f-b618-5a079c710fbf` — escalations, gaming mode announcements, operator relays.
- **Opus Perf Engineer:** `760c145c-4053-4d49-a67d-e7f1d546813c` — owns `perf-*` and `fix-wasm-memory` (`juice.rs`, `sprites.rs`, `quad_batch.rs`, `audio.js`, `relay/statics.rs`). Do not backfill.

---

## 7. Workstream Lead Log (2026-12-18)

All changes merged to `main` via standard merge-commit PRs (no force-push; `SIM_VERSION = 19` and `PROTO_VERSION = 6` unchanged).

### Phase 1 — Reviewed, Integrated CI Green, and Merged (`21b5636` -> `96a795e`)
Integrated all four local branches cleanly in `int/phase1-merge` (`2159644`) and ran full `scripts/ci.sh` (`rustc 1.97.1`, `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CI_JOBS=4`): `=== ci: all green` (fmt, deps, license-audit 643/643 + hygiene ok, wasm-bindgen pin, storage/kb/audio node tests, clippy `-D warnings` native/wss/wasm32, headless + wss + `join_e2e` + native client tests, trunk build, `p2p-proof` 20 turns Draw 0 errors, INV-2 seeds 1/7/42 + all 3 golden replays identical).

- **PR #11** (`docs-feedback-inbox` -> `96a4db1`): Feedback key layout, JSON schema, and owner-only reader docs (`docs/handoff/feedback.md`, `README.md`, `docs/playtest/llm-playtest.md`).
- **PR #12** (`playtest/replay-capture` -> `c499639`): Browser playtest seat harness + real `.artreplay` download capture, `replay-index.mjs`, PID seat lock, hazard bbox formatting, real touch events for the feedback iframe, Unlimited fail-fast, local paths removed.
- **PR #13** (`playtest/strategy-tooling` -> `522bae7`): CLI/browser strategy runner, kit, examples, docs, QA S-1..S-4 fixes, `!your_turn` re-plan.
- **PR #14** (`fix/playtest-round2-mechanical` -> `96a795e`): Round 2 scoring/overkill/KO attribution (already includes `fix/playtest-round2-scoring` @ `a79d16e` via `bccc802`), full scrollable Cast Log, material-prefix dedupe, Hub Codex loadout & rejoin preservation, Title Case Anvil labels, invalid-draft Save & Back disabled, P0B walk update, unreachable Practice-rotation client hack reverted to `known-issues.md` §2.

### Phase 2 — Inbox Triage & Targeted Fixes (`96a795e` -> `4057271`)
Checked private feedback inbox via `scripts/feedback-inbox.py` (41 notes total: 36 agent playtest notes from Dec 16–17 and 5 non-agent notes from Dec 17 on build `bb94757a6c3a2be2`; raw snapshot kept strictly outside the repository).

Merged fixes (verified on `int/phase2-merge` with `cargo fmt --check`, `scripts/license-audit.sh --check`, `node --check scripts/party-e2e.mjs`, `clippy -p ui -p client --all-targets -- -D warnings`, `ui` 172 passed, `client` 300 passed / 2 ignored):
- **PR #15** (`fix/lab-keybind-overlap` -> `e3fb617`): Added `KeyBinds::is_movement_key`; `Screen::Title` Lab shortcuts (e.g. `KeyF`) and Lab `KeyE` station interact now yield to remapped movement keys (fixes ESDF/custom layout overlap).
- **PR #16** (`fix/blast-chain-shake` -> `7639830`): Added chain-count damping and trauma cap (`blast_chain_shake_scale`, `blast_chain_trauma_cap`, `Juice::kick_blast`) so opening blasts keep full punch while long chains (e.g. a Gunpowder monolith) settle smoothly into a readable rumble.
- **PR #17** (`fix/party-e2e-idle-timeout` -> `4057271`): Keeps `seat2`'s 300s visible-idle timer fresh between visitor stages in `scripts/party-e2e.mjs` with trusted alternating `mouseMoved` nudges, without weakening either idle-disconnect assertion.

### Wave 3–4 — Merged PR #19–#30 (`e4e5ae8` -> `6276209`, `SIM_VERSION = 22`, `PROTO_VERSION = 6`, 58 runes, 5 starter books)
- **PR #19** (`perf/volcanic-monolith` -> `4bf6c95`): Fixed Volcanic Monolith hitstop freeze, unbounded pools, and redundant chain blasts; added `monolith_bench`.
- **PR #20** (`feat/gas-fluid-runes` -> `669dd79`): Gas & fluid runes (bringing the catalog to 58 runes).
- **PR #21** (`fix/feedback-and-hammer` -> `7279449`): Fixed 404 assets, added persistent top Feedback pill, reworked anvil hammer, added auto-deploy workflow.
- **PR #22** (`fix/feedback-noslash-and-modals` -> `1d09df3`): Root-relative `/feedback` assets and feedback pill on custom modals.
- **PR #23** (`feat/fast-playtest-daemon` -> `a4f2186`): `match serve` daemon, parallel bench shards, local timescale, and reactive gas sleep/ignition/scaling/arc conductance/knockback/tooltip polish.
- **PR #24** (`fix/gas-playtest-polish` -> `fa8757c`): Updated `SIM_VERSION` assertion 21 → 22 in `live1_lab1`.
- **PR #25** (`fix/playtest-tooling-polish` -> `b4a8367`): Completed DeepSeek QA tooling polish (**S-1, S-2, S-3, S-4, V-1, V-2** — explicit `end_turn` marker, `parseDoAcks` + retry fallback, `parsePreview` power/power_pct, invalid `.artreplay` classification, `CONTROLS.md` cleanup).
- **PR #26** (`fix/ci-deploy-nocolor` -> `d9fb66c`): Unset `NO_COLOR` cleanly for trunk in `deploy.yml`.
- **PR #27** (`feat/gas-observe-and-bots` -> `0e1cde1`): Exposed gas clouds in match observe and added bot gas awareness.
- **PR #28** (`fix/top-feedback-pill-layout` -> `68a347e`): Inline header feedback pill layout, 44px touch target, e2e & `/feedback` polish.
- **PR #29** (`fix/solo-sandbox-hover-and-ctrl-f8` -> `ec492f7`): Solo sandbox hover recovery, F8 modifier/modal guards, and Spellcraft save error tips.
- **PR #30** (`feat/gas-starter-spellbook` -> `6276209`): Added `Zephyr` 5th starter spellbook showcasing gas runes (5 total: Geoclast, Ignis, Vial, Volta, Zephyr).

### Wave 5 — Fixed on Branch `fix/relay-rqa-anvil-kit-docs`
- **RQA-1 (`P1`):** Idempotent in-flight join guard in `crates/ui/src/model/lobby.rs` (`btn.join.confirm`) and `crates/client/src/play.rs` (`ClientRooms::join`) preventing duplicate `WS /ws?room=...` sockets and ghost seats.
- **RQA-2 (`P1`):** Preserved `artificers.seat.v1` on `SessionEvent::Reconnecting` and `Failure::GaveUp` during reload rejoin in `crates/client/src/play.rs`, clearing only on definitive refusals/terminal failures or explicit leave.
- **Mobile Anvil overlap (`844×390`):** Reserved centered 88px gap in `crates/client/src/ui_view/view/touch_anvil.rs` toolbar so `btn.anvil.clear` never overlaps `btn.feedback.open`.
- **F2 `pickHighGround()`:** Fixed ceiling/roof targeting and hover-fuel vertical reach bounds in `scripts/playtest/strategy-kit.mjs`.

### Open / Deferred (Decision, Security Review, or Follow-Up)
- **RQA-3:** Remaining relay QA follow-up item after RQA-1/RQA-2.
- **Gas longevity (F3):** Tune gas cloud duration if live playtests find clouds lingering too long.
- **`bot:tactical` `vial`/`zephyr` pass-stalling (F4):** Fix tactical bot choosing pass with ready `Vial`/`Zephyr` gas/fluid spells.
- **`match new` map gravity/wind (F5):** Ensure CLI `match new` applies map gravity/wind consistently.
- **`statics.rs` RSS:** Relay static-asset serving RSS follow-up.
- **Volcanic Monolith performance:** Follow-up profiling beyond PR #19 if needed.
- **Default starter builds:** Idea to fill all slots in default spellbooks (design/content decision for Creative Lead; updates starter RONs and golden replays).
- **Party Practice rotation on kick (`known-issues.md` §2):** Requires server-side hangout rebinding and evicting kicked members from old rooms (relay/party security review).
- **Friendly-fire damage accounting:** Clamped teammate damage still accrues to `dealt`/`env` while KO credit excludes teammates (needs design call).
- **2v2v2 Skyforge spawns:** Spawn-order/map change affects sim init (needs design call + likely `SIM_VERSION` bump).
- **Odd-seed turn-1 KO:** Under Rule 12, burst KOs are intentional; keep an eye on unseeded test flakes only.
