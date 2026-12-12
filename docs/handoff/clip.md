# Handoff: CLIP, real browser clipboard + localStorage seat token (branch `clip-clipboard`)

Author: CLIP implementer (Gemini 4 Neon), 2026-12-11. Scope: wire real browser clipboard copy/paste (`navigator.clipboard` + DOM `paste` events + mobile-friendly Paste buttons) and `localStorage` relay seat-token persistence (`brimstroke.seat.v1`) into the browser client, with real-input P2P clipboard and mid-match relay reload e2e tests.

## What exists

### Contract commit (`19062f2`)

- **`crates/ui/src/ids/registry.rs` & `docs/ui-and-audio-spec.md` (UA §3.4 B, §3.4 C, §3.9 D):**
  - Added 4 mobile-friendly Paste button `UiQaId`s next to every code entry field:
    - `btn.join.paste_code` (`modal.lobby_join`, next to `input.join.room_code`)
    - `btn.p2p.paste_answer` (`modal.p2p_host`, next to `input.p2p.answer_code`)
    - `btn.p2p.paste_invite` (`modal.p2p_join`, next to `input.p2p.invite_code`)
    - `btn.import.paste` (`modal.import_code`, next to `input.import.code`)
- **`crates/ui/src/lib.rs`, `crates/ui/src/model/{mod,lobby}.rs`, `crates/ui/src/shell.rs`:**
  - Added `UiEffect::PasteFromClipboard(QaId)` and `HeadlessShell.external_clipboard` (default `false`, so headless/stub suites stay synchronous while `Mode::Real` on wasm fulfills clipboard reads asynchronously).
  - Tracked last clipboard operation (`ClipboardOp::{Copy(FixedId), Paste(FixedId)}`) so `UiAction::ClipboardFailed` gives honest user feedback: `"Copy failed — select and copy manually"` on the active copy toast, or `"Paste failed — tap the field and press Ctrl+V"` on the active modal error banner.
  - Added `extract_room_code_input` so pasting a `?room=XXXXXX` link or full URL into `input.join.room_code` extracts the 6-char room code automatically.
  - Updated `tests/ui/suite_b_lobby.json` and `tests/ui/suite_c_spellforge.json` to activate all 4 Paste buttons (100% UI-2 coverage).

### Browser clipboard, seat-token persistence & UI wiring (`f413733`)

- **Real browser clipboard (`crates/client/src/clipboard.rs`):**
  - **Copy (`write_text`):** on wasm32 (`Mode::Real`), `UiEffect::CopyToClipboard` calls `navigator.clipboard.writeText(text)` while still updating `shell.clipboard` (for tests). Guards against missing/null `navigator.clipboard` (e.g. insecure contexts) and catches Promise rejections cleanly with 0 console errors, queuing `ClipboardReply::Failed` so the toast updates honestly.
  - **Paste buttons (`read_text_into`):** clicking any of the 4 Paste buttons calls `navigator.clipboard.readText()` directly from the user gesture and queues `ClipboardReply::Replace { id, text }` (stripping CR/LF and trimming) or `ClipboardReply::Failed`.
  - **Keyboard / browser Paste (`install_listeners`):** attaches a DOM `paste` listener on `window` reading `ClipboardEvent.clipboardData.getData("text/plain" | "text")` into the focused Bevy text input (works across browsers without `clipboard-read` permission). A capture-phase `keydown` listener intercepts `Ctrl/Cmd+V` while a text input has focus and stops propagation to winit *without* calling `preventDefault()` so winit does not suppress the native `paste` event; if synthetic key events do not trigger a native `paste` event, a 0 ms fallback reads `navigator.clipboard.readText()`.
  - **Native builds:** all clipboard operations are no-ops (`sanitise_single_line` unit-tested on native).
- **Relay seat-token persistence (`crates/client/src/seat_storage.rs`, `crates/client/src/play.rs`):**
  - Stores `{room, token, origin}` in `localStorage` under versioned key `brimstroke.seat.v1` when a relay seat is granted (`Welcome` with `seat.is_some()` in `OnlineKind::Relay`). Never stores other sensitive data; never logs the token.
  - On wasm32 startup (`crates/client/src/ui_view/mod.rs` `setup`), if there is no `#p2p=` invite link in the URL and a valid record matching `window.location.origin` exists, calls `ClientRooms::rejoin_stored` (`OnlinePhase::Rejoining` → `Hello { token: Some(token), resume_seq: None }`).
  - Added fast catch-up in `Net::step` (`MAX_CATCHUP_TICKS = 64`, `CATCHUP_SLICE_MS = 10`, gated on `!ls.caught_up() && !ls.is_speculating()`) so a reloaded tab fast-forwards canonical replay ticks without stalling active speculation or playing stale audio/particles.
  - Clears `brimstroke.seat.v1` on match end (`over_sent`), on `Leave` / `close_room()`, or on relay refusal/disconnect during `OnlinePhase::Rejoining` (silently staying on `screen.title` with no modal error for stale tokens).
  - Native builds are no-ops; `stored_seat_round_trips_and_checks_origin` and `reloaded_guest_rejoins_mid_match_from_stored_token_and_converges` cover round-trip validation and mid-match rejoin natively.
- **Minimal modal layout & input edits (`crates/client/src/ui_view/{core,input,mod,view}.rs`):**
  - Localized view changes solely to `modal_layer` in `view.rs` (`paste_button_for` pairs each of the 4 code inputs with its Paste button in a `FlexDirection::Row` / `AlignItems::FlexEnd` row) to avoid conflicts with parallel unit U2.
  - Added `Ctrl/Cmd+A` select-all and `Ctrl/Cmd+V` typing guard in `input.rs`; `drain_clipboard` runs in `Update` before `sync` (even under `manual_clock`).
  - No `crates/sim` changes, no `SIM_VERSION` bump (`SIM_VERSION 11`, `PROTO_VERSION 3`), no `Cargo.toml`/`Cargo.lock`/`flake.lock` changes.

## Verification (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

All commands ran with `CARGO_TARGET_DIR=$HOME/.cache/spellpaint-target/clip` (no `target/` in worktree).

### 1. Contract tests (`ui`)
- **Command:** `nix develop .#headless --command cargo nextest run -p ui -j 4`
- **Result:** 19/19 passed (including `registry_covers_the_ui_spec`, `clipboard_failure_gives_honest_feedback_for_copy_and_paste`, `suites_pass_headless`, `crawler_finds_no_violations`).

### 2. Full CI (`scripts/ci.sh`)
- **Command:** `CI_JOBS=4 nice -n 10 scripts/ci.sh`
- **Result:** `=== ci: all green` (exit 0):
  - `cargo fmt --all --check`, `scripts/check-deps.sh` (`ok (10 crates)`), `scripts/check-wasm-bindgen.sh` (`ok`, pin `0.2.126`, `wasm-opt 129`).
  - Workspace clippy (native client included), `harness`+`net` `--all-features`, and `net` on `wasm32-unknown-unknown`: 0 warnings.
  - Headless nextest + doctests, `net --features wss`, `harness --features online` (`join_e2e`), native `client` nextest (including `reloaded_guest_rejoins_mid_match_from_stored_token_and_converges`, `stored_seat_round_trips_and_checks_origin`, `sanitises_multiline_clipboard_text`): all passed.
  - `trunk build`: `dist/client-f4b18be8945a771f_bg.wasm`.
  - `scripts/p2p-proof.sh`: `p2p-proof: all green` (16.5s, 0 console errors).
  - INV-2 native vs `wasm32-wasip1` (`wasmtime`): seeds 1 (`fb7c0953503db5ca`), 7 (`c9020135f20aaf9a`), 42 (`c28cb9a1cf0c9182`) and all 3 golden replays identical.

### 3. Browser UI walk Suites A–F + Real Suite F
- **Command:** `nice -n 10 nix develop --command node scripts/ui-walk.mjs`
- **Result:** 7/7 suites passed at 1280×720 (`Suite A` 18.0s, `Suite B` 85.5s, `Suite C` 64.5s, `Suite D` 43.8s, `Suite E` 38.4s, `Suite F` 24.1s, `Suite F (real)` 11.9s):
  - `UI-2 coverage (browser, real input): visible 336/336 registered ids (100%), activated 235/235 actionable (100%), 29 exempt`
  - `UI-8 layout findings at 1280x720: 0`
  - `UI-10 console errors: 0`

### 4. Real-relay Suite B (`--relay`)
- **Command:** `nice -n 10 nix develop --command node scripts/ui-walk.mjs --relay`
- **Result:** `pass Suite B (real relay): Relay Lobby, Seats & Match over scripts/relay-local.sh (77 steps, 30.5s)`, `UI-8 layout findings at 1280x720: 0`, `UI-10 console errors: 0`.

### 5. Real-relay mid-match reload e2e (`--e2e`)
- **Command:** `nice -n 10 nix develop --command node scripts/ui-walk.mjs --e2e --shots tests/out/clip`
- **Result:**
  - Verified `localStorage.getItem('brimstroke.seat.v1')` persisted `{room, token (32-hex), origin}` after guest join.
  - Guest WebSocket dropped at turn 2 → reconnected seamlessly.
  - Guest full `Page.reload` mid-match at turn 4 → routed across `fly-replay`, auto-rejoined from `localStorage`, and caught up to turn 4 in 21.2s.
  - Both pages finished with identical outcome and turn hash `eabdfa5c2ed9ae77` (5 turns, tick 1690) and both cleared `brimstroke.seat.v1` on match end.
  - `e2e: PASS: same outcome and final confirmed turn hash after WS drop + page reload; console errors 0`.

### 6. Real-browser clipboard P2P e2e (`--p2p`)
- **Command:** `nice -n 10 nix develop --command node scripts/ui-walk.mjs --p2p --shots tests/out/clip`
- **Result:**
  - **Part 1 (real browser clipboard, zero bridge typing of codes):** host clicked `btn.p2p.copy_invite` (real pointer) → verified `navigator.clipboard.readText()` (171 chars) → guest clicked `input.p2p.invite_code` and pressed real `Ctrl+V` → guest clicked `btn.p2p.copy_answer` → verified `navigator.clipboard.readText()` (126 chars) → host clicked `btn.p2p.paste_answer` → WebRTC connected in 3.4s; full 26-turn real-Sim match finished with identical outcome and turn hash `7c15b54451bd61d6`.
  - **Part 2:** `#p2p=` URL auto-fill + host `pagehide` → guest `toast.lobby.host_left` in 191 ms.
  - **Part 3 (clipboard denied):** `Browser.setPermission` denied for `clipboard-read` and `clipboard-write` → Paste gave honest error `"Paste failed — tap the field and press Ctrl+V"`, Copy gave honest toast `"Copy failed — select and copy manually"`, 0 console errors.
  - `p2p-e2e: PASS: match identical (26 turns, hash 7c15b54451bd61d6), HostLeft toast in 191 ms, console errors 0`.

### 7. Creative Lead Visual Review (Neon)
- Reviewed 6 screenshots under `tests/out/clip/` (`00a-join-modal-paste.png`, `01-p2p-host-modal.png`, `02-p2p-join-modal.png`, `09-import-modal-paste.png`, `10-clipboard-denied-feedback.png`, `04b-relay-reloaded-guest.png`).
- **Verdict:** **VISUAL GO** — confirmed clean inline bottom-aligned `Paste` buttons across all 4 modals with safe truncation, honest clipboard toast and denied-paste error strip, and clean mid-match guest auto-rejoin after reload.
