# QA and playtest coverage map

Living document (AGENTS rule 13). Each QA cycle widens it: move rows from **uncovered** to
**covered**, and record which playtest findings became permanent automated regression tests.
Owner: PM; every QA unit updates it in its report commit. State as of main `a670a86` + QA-Driver
(2026-12-12), SIM_VERSION 12, PROTO_VERSION 3.

## 1. Automated suites (run in `scripts/ci.sh` or the walker)

| Area | Covered by | Notes |
| :--- | :--- | :--- |
| Determinism, native vs wasm (INV-2) | `ci.sh` seeds 1/7/42 hash trails; golden corpus `tests/replays/*.json` (3 matches: 2× duel, 1× 3-player) | Corpus re-recorded once per SIM_VERSION bump |
| Sim invariants under bots | `harness` bot matches; C4 100-match soak (`cargo test -p harness --test c4_soak -- --ignored`) | Soak is manual, not in CI |
| Cellular automaton / chain reactions | `tests/ca/**` fixtures; `content` C4 tests incl. the 64×64 gunpowder block | |
| UI model (headless) | `crates/ui` walk: suites A–F headless, UI-2 coverage, random crawler (UI-3/4/5) | |
| Browser UI, desktop | `scripts/ui-walk.mjs` suites A–F at 1280×720 (also run at 1920×1080 for U2); real-sim Suite F | UI-2 100%, UI-8 layout, UI-10 console errors |
| Relay rooms (browser) | `ui-walk.mjs --relay` (Suite B real relay); `--e2e` two pages: WS drop + reconnect, **page reload rejoin from localStorage** | Also run against the live Fly app after each deploy |
| Mobile landscape (browser) | `ui-walk.mjs --mobile` at 844×390 and 800×360 (touch emulation, portrait gate, `#brimstroke-kb-bar`, hold pads, slingshot + cancel, pinch-zoom) | CompactTouch layout landed in Mob-1/2/3 |
| Browser QA-Driver (eyes & hands) | `scripts/qa-seat.mjs` + `scripts/qa-seat-smoke.mjs` (`--smoke`): two relay seats play end-to-end via `commands.jsonl` only (real hit-tested mouse/key/touch input, `--turn-timer Unlimited` via real clicks, `screen.png` + raw `ui.md`), desktop 1280×720 + touch 844×390 | Ready for live LLM browser playtests (QA5+, runbook `docs/playtest/qa-seat.md`) |
| P2P (browser) | `scripts/p2p-proof.sh` (CI); `ui-walk.mjs --p2p`: **real Copy / Ctrl+V / Paste**, `#p2p=`, HostLeft, denied clipboard | Chromium only |
| Native online | `harness --features online` `join_e2e` (`sp host` / `sp join`) | |
| Relay deploy image | `scripts/stage-deploy.sh --smoke` (local Docker) | Before every deploy |

## 2. Live agent playtests

| Round | Method | Coverage |
| :--- | :--- | :--- |
| QA1–QA2 | `sp match` CLI, LLM seats (Haiku, Sonnet, Neon) vs bots | Both starter maps, 1v1 |
| QA3 | `sp match` CLI, Neon vs tactical bot; one online relay match | Both maps; relay host = joiner byte-identical |
| QA4 | `sp match` CLI, Neon vs tactical bot (incl. seat 2); one online match **on the live deploy** | Pure cooldowns, chain reactions, Volta order |

## 3. Uncovered (widen next)

- **Rendered visual playtests (live QA5+ rounds)**: the browser QA-Driver harness (`scripts/qa-seat.mjs` +
  `scripts/qa-seat-smoke.mjs`) is now built and verified at 1280×720 and 844×390 touch; live agent playtest
  rounds (Visual Auditor, Mechanic/Chaos Auditor, firewalled Naive First-Timer, and creative-UI tasks below)
  are now unblocked for QA5+ (`docs/playtest/qa-seat.md`).
- **Real-device mobile smoke checks**: emulated 844×390 and 800×360 touch are covered by `ui-walk.mjs --mobile`
  and `qa-seat.mjs`; physical iOS Safari / Android Chrome smoke checks remain uncovered.
- **Player counts** above 2 in live play (only one 3-player golden replay); 4-player rooms never played.
- **Map sizes** S/M/L and custom sizes (Map-0); only the two starter maps today.
- **5+2 Artificer spellbooks** (after the refactor); custom Spellforge books in live play.
- **Firefox and Safari** for P2P and the client; only Chromium is exercised.
- **Long sessions**: rematches, many rooms per Machine, relay memory over hours.
- **Sudden death / Lava Tide** reached deliberately (QA matches end in 5–7 turns).

## 3a. Customization and sharing flows (operator addendum to rule 13, 2026-12-12)

Playtests cover the creative UIs, not only matches. Browser eyes-and-hands seats get **real creative tasks**
and report UX friction and confusion as well as bugs; the automated walk suites grow alongside to cover each
flow end to end.

| Flow | Automated today | Agent-playtested | Example creative task for a seat |
| :--- | :--- | :--- | :--- |
| Spellforge / Spellcraft (4 wands now; 5+2 with Ultimates after SB) | Suite C (headless + browser) | no | "Craft a chaotic Ultimate and win a duel with it" |
| World Canvas (S/M/L + custom sizes after Map-0/2) | Suite D | no | "Paint a map with a chain-reaction trap and play it" |
| Pixel Wardrobe / Artificer look | Suite E | no | "Make an Artificer look and share it with a friend" |
| Profiles: export / import / merge / sync (Prof-1/2) | not built | no | "Import a friend's profile without losing your own" |
| Unified Library Browser, search and filters | not built | no | "Find a Medium map someone shared in your party" |
| 1-click Share, Party Auto-Share | not built (share codes: Suite C/D/E export) | no | "Share your spellbook link; the friend equips it" |
| Community Gallery (publish, browse, remix, report) | not built | no | "Remix a popular map and publish it" |

## 4. Findings that became regression tests

| Finding | Test |
| :--- | :--- |
| QA3 R1 (`move_to` airborne fall damage) | `crates/harness/tests/match_cli.rs` `r1_m1_t6_move_to_lands_safely_and_preview_warns_fall_momentum` (fresh-match form since SIM 11) |
| QA3 R2 (status-damage line order) | `match_cli.rs` `r2_causal_status_damage_and_pre_landing_moved_on_m1_log` |
| QA2 N1/N9/N12 (causal event lines, bounded retreat, off-map shots) | `match_cli.rs` `event_lines_are_causal_and_complete` |
| No real clipboard / reload lost the seat (Fable mobile audit) | `p2p-e2e.mjs` real Copy/Ctrl+V/Paste + denied-clipboard parts; `relay-e2e.mjs` mid-match reload; `relay_e2e.rs` `reloaded_guest_rejoins_mid_match_from_stored_token_and_converges` |
| Crawler UI-5 false positive on re-selecting the active tool | `crates/ui/src/walk.rs` UI-5 rule (c68d9bb) |
| QA4 Q4-1…Q4-8 | Q4F (9f16044): one discriminating test per finding in `crates/sim`, `crates/agent`, `crates/harness` (see `docs/handoff/q4f.md`) |
