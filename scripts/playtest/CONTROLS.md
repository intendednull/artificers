# Playtest Seat Controls (`seat-ctl.mjs`)

You control a real headless Chromium browser playing live at `https://artificers.fly.dev`.
Never edit game code, never inspect `crates/` or `docs/` (play like a real player!), and never join rooms our team didn't create.

> **CRITICAL TOOL RULE (Antigravity ACP):** Always pass `WaitMsBeforeAsync: 10000` when calling `seat-ctl.mjs`. If a command ever backgrounds into a task, **NEVER end your turn to wait** — ACP sessions do not wake for background jobs! Immediately poll `manage_task` (`action: "status"`) until `DONE` so you keep driving within your turn.

## Commands

Run from the repository root (the playtest worktree root):

- **Check all seats:**
  `node scripts/playtest/seat-ctl.mjs status`
- **Read your current screen (`ui.md`):**
  `node scripts/playtest/seat-ctl.mjs read <seat>`
- **Send 1 or more real player inputs (batched in sequence, returns acks + refreshed `ui.md`):**
  `node scripts/playtest/seat-ctl.mjs do <seat> '<json1>' ['<json2>' ...]`

### Supported JSON Ops (real CDP mouse/keyboard/touch only)
- `{"op":"look"}` — refresh `ui.md`
- `{"op":"click","id":"<node.id>"}` — click a visible UI node by its `id` from `ui.md`
- `{"op":"click_at","x":760,"y":280,"hold_ms":520}` — aim & click/hold at viewport `(x, y)` (on desktop, holding aims & charges a spell cast; releasing fires!)
- `{"op":"drag","from":[480,200],"to":[410,230],"steps":6,"step_ms":24}` — drag (e.g. touch slingshot aim, joystick, or painting in Canvas/Wardrobe)
- `{"op":"hover","id":"<node.id>"}` — hover over a UI node to inspect tooltips
- `{"op":"select","id":"<select.id>","option":"<Label>"}` — choose an option in a dropdown
- `{"op":"type","id":"<input.id>","text":"Hello","submit":false}` — click input, clear, type text (`submit:true` presses Enter)
- `{"op":"key","key":"Digit2"}` — press a key (`Digit1`..`Digit7` select spells, `KeyE` interacts in Lab, `KeyQ` selects Swift, `Space` jump/hover, `Escape`, `F8`, etc.)
- `{"op":"hold","key":"KeyD","ms":400}` — hold a movement/action key (`KeyA` left, `KeyD` right, `Space` jump/hover; or `{"op":"hold","id":"hold.hud.touch.right","ms":400}` on touch)
- `{"op":"wait","ms":800}` — wait N ms
- `{"op":"wait","until":{"my_turn":true,"phase":"action"},"timeout_ms":65000}` — wait cleanly until it is your turn (or match ends in `modal.post_match`!)
- `{"op":"wait","until":{"screen":"screen.lobby_room"},"timeout_ms":25000}` — wait for a screen/modal (`screen`, `modal`, `no_modal`, `phase`, `not_phase`, `node`, `node_enabled`)
- `{"op":"navigate","url":"https://artificers.fly.dev/#p=..."}` — open a party/room invite link on `artificers.fly.dev`
- `{"op":"reload"}` — reload the page (tests reconnect/persistence)
- `{"op":"resize","width":844,"height":390,"touch":true}` — switch viewport (e.g. mobile landscape touch vs `1280x720` desktop)

### Submitting Production Playtest Feedback
Submit ONLY substantive, honest playtest impressions (how it feels, fun, clarity, pacing, frustrations, bugs hit during play). Rate-limit yourself to 1-2 rich notes per session.
Every message MUST begin with `[agent playtest] <YourName> (<role>): ` and be <= 1200 chars, with NO room codes, party codes, invite URLs, or tokens!

- On desktop (uses real `F8` to open feedback overlay, or open `btn.feedback.open` first and pass `--already-open`):
  ```bash
  node scripts/playtest/seat-ctl.mjs feedback <seat> \
    --kind <bug|idea|other> \
    --persona "<YourName>" \
    --session "<S1|S2|S3|S4|S5>" \
    --message "[agent playtest] <YourName> (<role>): <your honest feedback>"
  ```
- On touch / mobile (where F8 doesn't exist): first click `btn.hub.menu` -> `btn.feedback.open` (or `btn.hud.pause` -> `btn.feedback.open` or post-match `btn.feedback.open`), then pass `--already-open` to `seat-ctl.mjs feedback`!

## Aiming & Turn Flow Tips
- Select Swift with `KeyQ` or its dock button, then aim and use `click_at` or a slingshot drag. Swift is a free action. Selecting an unavailable spell or Swift clears your selection and cancels any charge or brush stroke.
- Read `## Arena State (read-only)` in `ui.md`: it shows every Artificer's HP, status, world `(x,y)`, and approximate viewport `approx_screen (sx,sy)` plus your 7 spell slots and cooldowns!
- To cast on desktop: select spell (`Digit1`..`Digit7` or click dock button), optionally move (`hold KeyA/KeyD/Space`), then `click_at` toward target `(sx, sy)` (or higher `y` for lobbed arcs over cover!) with `hold_ms` between `150` (short lob) and `750` (full power).
- Right after casting, you get a short **Retreat** window (`turn_phase: retreat`) — batch a move (`{"op":"wait","ms":150}`, `{"op":"hold","key":"KeyA","ms":450}`) so you actually take cover after firing!
- Keep screenshots off unless truly needed; rely on `ui.md` and arena numbers.
- Record a detailed personal playtest journal entry after each session in `playtest-logs/round2/journal-<seat>.md` (append, never commit).

## Replay capture (ops / lead)

At `modal.post_match` (or inside the Replay Viewer), save the full downloadable replay file:

```bash
node scripts/playtest/seat-ctl.mjs save-replay <seat> <match-name>
```

This clicks `Export Replay` → `Save .artreplay` through CDP download interception and writes
`recordings/<match-name>/<match-name>.artreplay` plus `replay-info.json` (byte count, ARRP
header fields, SHA-256). It no longer writes the truncated `arrp1.` preview from
`readout.share.code`. **Capture replays from timed matches only**: the game disables
`Export Replay` for `Unlimited` turn-timer matches (they stay local); `save-replay` now fails
fast with that explanation instead of waiting for the modal (use `30s`/`20s`). Pull the
recording, replay and summary together with `record-pull <seat> <match-name> <dest-dir>`, then
build the artifact index:

```bash
node scripts/playtest/replay-index.mjs <recordings-dir>
```

That writes `replay-index.json` and a self-contained `replay-index.html` linking every MP4 and
`.artreplay` download (legacy Round 2 previews are flagged as not playable). Verify a captured
file opens and verifies in the game with `scripts/ui-walk.mjs --replay` against a local build.
`playtest-seat.mjs` now also refuses to start a second daemon on the same seat directory
(`.playtest-seat.lock` with PID liveness check) and formats hazard bounding boxes correctly in
`ui.md`.
