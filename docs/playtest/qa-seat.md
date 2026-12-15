# Browser QA-Driver runbook (`scripts/qa-seat.mjs`)

"Eyes and hands" browser harness for live LLM playtesting of Artificers. Complements the headless
CLI runbook (`docs/playtest/llm-playtest.md`) by putting an agent in a real rendered Chromium seat
using **only real hit-tested synthetic input** (mouse, keyboard, touch via CDP) — never semantic
test-bridge clicks (`act`/`cmd`). The UI bridge is read-only, used solely to emit raw `ui.md`
snapshots and resolve QA node ids to their on-screen bounds.

## 1. Prerequisites & launching seats

Run inside the flake dev shell (`nix develop`, which sets `$PLAYWRIGHT_BROWSERS_PATH`) with a
built `dist/` (`trunk build`, pointing `CARGO_TARGET_DIR` at your shared target cache so no
`target/` is created in the worktree).

```bash
# One desktop seat against the local relay (auto-starts scripts/relay-local.sh on :18080)
node scripts/qa-seat.mjs --dir /tmp/qa/seat1 --viewport 1280x720 --turn-timer Unlimited

# Two seats sharing one headless browser (isolated BrowserContexts, desktop + phone touch)
node scripts/qa-seat.mjs \
  --seat host=/tmp/qa/host@1280x720 \
  --seat guest=/tmp/qa/guest@844x390 \
  --turn-timer Unlimited

# Two separate processes against the live app
node scripts/qa-seat.mjs --dir /tmp/qa/p1 --viewport 1280x720 --relay-origin https://artificers.fly.dev --turn-timer Unlimited
node scripts/qa-seat.mjs --dir /tmp/qa/p2 --viewport 800x360  --relay-origin https://artificers.fly.dev
```

- **Viewports:** `1280x720` (desktop mouse/keyboard), `844x390` and `800x360` (mobile landscape
  with CDP touch emulation enabled automatically whenever `W <= 960 && H <= 480`; override with
  `--touch` / `--no-touch`).
- **Widened turn timers (`--turn-timer`):** LLM seats need extra time per turn to inspect
  `screen.png` and `ui.md`. Pass `--turn-timer Unlimited` (or `30s`) to the host seat: when the
  seat enters `screen.lobby_room` as room admin, `qa-seat.mjs` opens `Match Rules`
  (`btn.lobby.toggle_rules`) and picks `Unlimited` in `select.lobby.turn_timer` using real clicks
  (never the bridge), then collapses the drawer again. Agents can also set lobby rules manually
  via `click` + `select` commands.
- **Audio & cleanup hygiene:** Chromium always starts with `--mute-audio` (AGENTS rule 4) in its
  own process group and is killed on exit, uncaught error, or `SIGINT`/`SIGTERM`/`SIGHUP`.
- **CI-style smoke test:** verifies desktop (`1280x720`) and touch (`844x390`) two-seat matches
  end to end through `commands.jsonl` only, with 0 console errors:
  ```bash
  node scripts/qa-seat-smoke.mjs
  # or: node scripts/qa-seat.mjs --smoke
  ```

## 2. Operating a seat turn by turn

Each seat owns a directory containing:

| File | Direction | Contents |
| :--- | :--- | :--- |
| `screen.png` | Seat → Agent | Real rendered viewport PNG screenshot |
| `ui.md` | Seat → Agent | Raw, unsummarised visible `UiSnapshot` table (id, role, label, value, enabled/selected, bounds), screen/modals, turn phase, whose turn, timers, open dropdown options, `#artificers-kb-bar` state, and the last N event/toast lines |
| `commands.jsonl` | Agent → Seat | Append-only queue of newline-terminated JSON commands |
| `acks.jsonl` | Seat → Agent | Monotonic `{seq, ok, error?, took_ms}` lines appended **after** `screen.png` and `ui.md` are atomically refreshed |
| `meta.json` | Seat → Agent | Readiness flag (`ready: true`), viewport, layout, current `seq`, and `console_errors` |

### Agent loop

1. Wait for `meta.json` to report `"ready": true`, then read `ui.md` and inspect `screen.png`.
2. Append one JSON command line (ending in `\n`) to `commands.jsonl`.
3. Poll `acks.jsonl` until line `seq` appears; check `ok` (if `false`, read `error` and recover).
4. Read the refreshed `ui.md` and `screen.png` and decide the next input.
5. Append `{"op":"quit"}` when finished.

### Command reference (`commands.jsonl`)

| Op | Example | Real CDP input performed |
| :--- | :--- | :--- |
| `look` | `{"op":"look"}` | None; refreshes `screen.png` and `ui.md` |
| `click` | `{"op":"click","id":"btn.title.create_room"}` | Resolves node bounds, clicks/taps centre (add `"force":true` to click a disabled node) |
| `click_at` | `{"op":"click_at","x":820,"y":260,"hold_ms":550}` | Mouse click/charge-hold (desktop) or touch tap/hold at CSS `(x, y)` |
| `hover` | `{"op":"hover","id":"card.forge.module.0"}` | `mouseMoved` to node centre or `{x, y}` |
| `drag` | `{"op":"drag","from":[470,170],"to":[400,200],"steps":6}` | Pointer drag (desktop mouse drag, or touch slingshot / canvas stroke); accepts QA ids, `[x,y]`, `{x,y}`, or `path` |
| `select` | `{"op":"select","id":"select.lobby.turn_timer","option":"Unlimited"}` | Real click on select node, then real click on the matching option's drawn rect |
| `key` | `{"op":"key","key":"Escape"}` / `{"op":"key","key":"KeyD","hold_ms":400}` | Real `Input.dispatchKeyEvent` (`Ctrl+`/`Shift+` combos or `keys: [...]` multi-key holds) |
| `type` | `{"op":"type","id":"input.join.room_code","text":"ABC234"}` | Clicks/taps input, clears with real `Backspace`, types chars via real key events, blurs (`Tab` on desktop; real tap on `#artificers-kb-done` on touch) |
| `hold` | `{"op":"hold","id":"hold.hud.touch.right","ms":450}` | Holds touch pad (`id`/`ids`), keyboard key (`key`/`keys`), or pointer (`x`,`y`) for `ms`, then releases |
| `wait` | `{"op":"wait","until":{"phase":"action","my_turn":true},"timeout_ms":30000}` | Real-time wait (`ms` or read-only `UiSnapshot` predicate: `screen`, `modal`, `no_modal`, `phase`, `not_phase`, `my_turn`, `banner`, `node`, `not_node`, `node_enabled`, `node_selected`, `node_value`, `settled`, `round_gte`) |
| `reload` | `{"op":"reload"}` | Real browser `Page.reload` (tests localStorage seat rejoin) |
| `quit` | `{"op":"quit"}` | Cleanly closes the seat |

**Moving and casting cheatsheet:**
- **Desktop (`1280x720`):** move with `{"op":"hold","key":"KeyD","ms":400}` (or `KeyA`, `Space` to hover); pick a wand with `click` on `btn.hud.wand.0..3` or `key` `Digit1..4`; aim + charge-cast by clicking open arena with `{"op":"click_at","x":800,"y":260,"hold_ms":600}` (`1200ms` = full power).
- **Mobile touch (`844x390` / `800x360`):** move with `{"op":"hold","id":"hold.hud.touch.right","ms":450}` (or `ids: ["hold.hud.touch.right","hold.hud.touch.hover"]` for multi-touch); cast by pulling back on open arena (`canvas.hud.world`, > 16 px deadzone) with `{"op":"drag","from":[470,170],"to":[400,200],"steps":6}`.

## 3. Adjudicating findings before fixing

1. **Rule 12 (wildly OP party balance):** judge crashes, softlocks, broken hit-testing, layout
   overlap/clipping, readability, and genuinely unfun traps (e.g. losing before acting). Do **not**
   report dramatic one-turn KOs, runaway chain reactions, or seat win skew as competitive-balance
   bugs unless the match becomes unreadable or unfun.
2. **Spec adjudication:** before opening a fix unit, cross-check every finding against
   `docs/creative-design.md`, `docs/ui-and-audio-spec.md`, `docs/tech-architecture.md`,
   `docs/handoff/mobile-spec.md`, and `docs/playtest/known-issues.md`. If code and spec disagree,
   escalate to the spec owner rather than silently picking one.
3. **Permanent regressions (rule 13):** every confirmed bug gets an automated regression test and
   updates `docs/playtest/coverage-map.md` and `docs/playtest/known-issues.md`.

## 4. QA5 archetype briefing stubs (copy-paste)

Fill `{SEAT_DIR}`, `{VIEWPORT}`, `{TASK}`, and `{ROOM_NOTE}` before launching the agent.

### A. Visual Auditor

> You are the **Visual Auditor** for Artificers QA5, operating a live browser seat at `{SEAT_DIR}`
> (`{VIEWPORT}`). Read `docs/ui-and-audio-spec.md`, `docs/handoff/mobile-spec.md` (if on touch),
> and `docs/playtest/known-issues.md` before starting; do not re-report items in §2/§3 unless they
> regressed.
>
> Drive the game **only** through `{SEAT_DIR}/commands.jsonl` (poll `{SEAT_DIR}/acks.jsonl`, then
> inspect `{SEAT_DIR}/screen.png` and `{SEAT_DIR}/ui.md`). Task: `{TASK}` {ROOM_NOTE}
>
> Audit every screen, modal, HUD state, and transition you reach:
> - Layout & hit-testing: clipped/off-screen elements, overlapping buttons, cramped touch targets
>   (< 44 px, pads < 48 px), broken dropdowns or virtual keyboard bar occlusion.
> - Visual clarity: contrast, typography, player-identity markers (`(You)`, turn banner, active
>   glow), cooldown readability, callouts/toasts, and post-match stats alignment.
> - Console hygiene: note if `console_errors` in `ui.md` ever rises above 0.
>
> Report findings sorted by severity (`blocker | major | minor | polish`) with screenshot step,
> viewport, observed vs expected (citing the spec section), and judge under AGENTS rule 12.

### B. Mechanic / Chaos Auditor

> You are the **Mechanic / Chaos Auditor** for Artificers QA5, operating a live browser seat at
> `{SEAT_DIR}` (`{VIEWPORT}`). Read `docs/creative-design.md`, `docs/playtest/known-issues.md`
> (especially §1 recently-fixed items to re-verify), and AGENTS rule 12 before starting.
>
> Drive the game **only** through `{SEAT_DIR}/commands.jsonl` (poll `{SEAT_DIR}/acks.jsonl`, then
> inspect `{SEAT_DIR}/screen.png` and `{SEAT_DIR}/ui.md`). Task: `{TASK}` {ROOM_NOTE}
>
> Actively stress-test gameplay and edge cases:
> - Chain reactions, stains, terrain destruction, overhead rigs, brush/mortar/teleport spells,
>   cooldowns, retreat movement, and sudden death.
> - Input edge cases: rapid wand switching, charge cancel / slingshot cancel, mid-turn hover +
>   walk, pause/resume, and (on relay) page reload rejoin.
> - Re-verify §1 recently-fixed items on a fresh viewport/seat.
>
> Judge under AGENTS rule 12: absurd combos and big swings are **good**; report crashes,
> softlocks, desyncs, impossible physics, broken hit-testing, misleading HUD readouts, or
> unreadable chaos. Include repro steps (`commands.jsonl` seq + turn) and spec references.

### C. Firewalled Naive First-Timer (NO specs, NO known-issues)

> **Firewall rule for the coordinator:** do **not** give this agent `docs/creative-design.md`,
> `docs/ui-and-audio-spec.md`, `docs/tech-architecture.md`, `docs/playtest/known-issues.md`,
> `AGENTS.md`, or any QA id cheat sheet. Give only the stub below and the seat directory.

> You are playing a browser game for the very first time, with no manual. You control the game
> through the folder `{SEAT_DIR}`:
> - Look at `{SEAT_DIR}/screen.png` and `{SEAT_DIR}/ui.md` to see the screen and clickable elements.
> - Append one JSON command per line to `{SEAT_DIR}/commands.jsonl` (`click`, `click_at`, `drag`,
>   `select`, `type`, `key`, `hold`, `wait`, `look`), wait for its matching `seq` in
>   `{SEAT_DIR}/acks.jsonl`, then look again.
>
> Your goal: `{TASK}` {ROOM_NOTE}
>
> Play naturally and think aloud briefly each step. Keep a running diary of:
> 1. Anything that confused you (labels, icons, controls, whose turn it was, which character was
>    yours, why a button or spell did or didn't work).
> 2. Any moment you misclicked, got stuck, or had to guess.
> 3. What felt great and fun vs what felt frustrating or slow.
>
> At the end, list your top friction points and bugs in plain language from a first-time player's
> point of view.
