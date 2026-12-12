# Handoff: I2a, relay rooms (branch `i2a-relay-rooms`)

Author: I2a implementer (Claude Opus 5.5), 2026-12-11.

## Play it

```fish
bash -c 'cd /storage/projects/spellpaint-p1 && nix develop --command trunk build && scripts/relay-local.sh'
```

Open <http://127.0.0.1:18080/> in two browser profiles (or one normal and one private window).
In one, **Create Room**, then confirm. In the other, **Join Room** and type the code shown in the
first lobby. The page's own origin is the relay, so the same build works behind the dev proxy and
on Fly. A build served by `trunk serve` on another port has no relay: Create Room shows
`err.create.server_failed`.

## What exists

### Relay rooms in `Mode::Real` (`crates/client/src/play.rs`, `relay_link.rs`)

- **One session type for every room.** `play::Net` holds a `Session<AnyTransport, Sim, Factory>`
  and a `Link`:
  - `Link::Local`: the in-tab `RoomHost<Loopback>`, as before.
  - `Link::Remote`: only our transport.
  - `relay_link::AnyTransport` boxes any `net::Transport`. P2P (I2b) is a third maker of
    `AnyTransport` plus a `RoomTransport::P2pHost` branch in `ClientRooms::create`. `Net`,
    `Session` and the match code do not change.
- **Endpoint** (`relay_link::Endpoint`, one per thread):
  - Browser: `POST {location.origin}/api/rooms` through inline-JS `fetch` (8 s abort), then
    `WsWeb` to `ws(s)://{host}/ws?room=CODE`. No web-sys features were added to the client.
  - Native: `$BRIMSTROKE_RELAY` (default `http://127.0.0.1:18080`), a blocking `POST`, then
    `WsNative`. This is for dev only.
  - Tests install their own with `set_endpoint`.
- **Nothing blocks on the network.**
  - `ClientRooms::create(Relay)` and `join` return nothing at first. `RoomService::tick` polls
    the create request, pumps the session and turns `SessionEvent`s into `UiAction`s:
    - `Welcome` → `RoomJoined` + `Transport(Relay{rtt})`. The creator then uploads the first
      starter level and sets the mode.
    - A refusal or lost connection before `Welcome` → `CreateFailed` / `JoinFailed(code)`
      (an unknown code gives `err.join.not_found`).
    - `Error(NotAdmin | CannotStart)` → `JoinFailed`.
    - `Reconnecting` / `Reconnected` → `Transport(Reconnecting)` / `Transport(Relay)`.
    - `Failed` in the room (kicked: `BadToken`; room gone; gave up) → `JoinFailed(code)`. The
      model then leaves to the title with a toast.
    - Lobby changes → `LobbyChanged`.
    - `Session::claim_tokens()` → `ClaimTokens`.
  - `busy()` stays true while creating or joining, for up to 3 s after a lobby request until the
    lobby changes and then stays quiet for 250 ms, and while a level is still reaching our
    seats. Walkers with a manual clock wait on it.
  - A remote session runs on the wall clock, so pings, liveness and backoff work while a walker
    drives the UI clock.
- **Lobby over the real `RoomCore`:** add bot (Easy, Tactical, LLM Harness Slot), kick, team,
  spellbook (owned seats get a preset once, without duplicate sends), map (blob upload + acks),
  timers, LLM think time, ready, start and leave.
- **Match:** `Start` builds the lockstep exactly as for local rooms. `ClientSim` begins the match
  when the `Start` log entry arrives, which can be after the lobby says `started`. Bots belong to
  the admin and run in the admin's client. A relay match is never paused by a modal; the pause
  menu shows `badge.pause.live_clock`. Concede and forfeit go through the room.
- **Reconnect by token:** F1/F2's `Session` does the protocol. The client counts completed
  reconnects (`state().reconnects` on the game bridge).
- **Game bridge `state()`** also reports:
  - `hash`: the last confirmed turn hash;
  - `hashes`: the trail length;
  - `transport`;
  - `reconnects`.

### Neon's lobby ruling (contract `18b8d80`, plus the view here)

- `readout.lobby.llm_token.<idx>` / `btn.lobby.copy_llm_token.<idx>`: admin only, for an
  unclaimed LLM Harness Slot whose claim token has arrived.
  - The view masks the token as `a1b2…9f0e`; the snapshot value is the full 32-hex token.
  - "Copy Token" copies the whole token; the toast reads "Claim token copied".
  - Seat rows wrap (`flex_wrap`, `row_gap: 4`), so the pair sits on a sub-line.
- `select.lobby.llm_think`: below Retreat Timer; drives `LobbyOp::SetLlmThink`.

### UI model fixes (`ui`, behaviour only, no pub type change)

- **Seat follows its owner on `LobbyChanged`.** A relay kick shifts indices: before the fix, a
  guest at seat 2 would act as seat 2 after seat 1 was kicked.
- **Map name follows the lobby's level.** A relay room picks its level after `Welcome`, and the
  host can change it. Before the fix the Map select read "—", and a guest's stayed stale.
- **A fatal `JoinFailed` while in a room** (`BadToken`, `RoomNotFound`, `RoomFull`,
  `InProgress`, `TooLarge`) → title + `toast.lobby.host_left`:
  - "You were removed from the room" for `BadToken`;
  - otherwise "Lost the room: it closed or the relay is unreachable".
  - The ID and copy need Neon's review (UA uses `host_left` for P2P host-leaves).

### Tests

- **Native e2e** (`crates/client/src/relay_e2e.rs`): two full UI cores, each on its own thread,
  talk to a relay `RoomHost` on a third thread over a channel transport. Everything above the
  socket is the browser's code.
  - `two_clients_play_a_relay_match_with_a_reconnect`: create, join, ready, start, then play to
    the natural end through the game bridge. The guest's connection is killed at turn 2 and
    reconnects. Both clients have the same outcome and final confirmed hash.
  - `relay_join_errors_kick_and_llm_slot`:
    - joining an unknown code fails;
    - the admin sees and copies the claim token;
    - a tokenless joiner gets a new seat (PROTO 2);
    - kicking the slot moves the guest from seat 2 to seat 1 and its controls follow;
    - kicking the guest sends it to the title with the toast.
- **Browser, real relay:** `scripts/ui-walk.mjs --relay` runs `tests/ui/relay/suite_b_relay.json`
  (77 steps).
  - It starts `scripts/relay-local.sh` unless something already answers on :18080, and loads
    the page from the proxy.
  - Coverage: join error, create, Fly Relay badge, copy link, bots, LLM slot + token + copy, think
    time, kick, team, spellbook, map, turn timer, ready, start, the match on the relay, pause
    live clock, forfeit, post-match, back to the title with no leaks.
- **Two-page e2e:** `scripts/ui-walk.mjs --e2e [--shots DIR] [--full]` (`scripts/relay-e2e.mjs`).
  - Two isolated browser contexts: the host creates a room and the guest joins by code.
  - They play over the relay, casting through the game bridge.
  - The guest's WebSocket is closed at turn 2 (a `WebSocket` wrapper is installed before page
    scripts) and must reconnect.
  - The guest forfeits at turn 6 (`--full` plays to the natural end).
  - Both pages must report the same outcome and the same final confirmed turn hash, with 0
    console errors.
  - Screenshots go to `tests/out/i2a/e2e/`:
    - `00-relay-lobby-llm-token.png`
    - `01-relay-lobby-host.png`
    - `02-relay-lobby-guest.png`
    - `04-relay-match-host.png`
    - `05-post-match-*.png`
  - The walker's relay shots are in `tests/out/i2a/walk-relay/1280x720/`.

## Deploy gate (`docs/deploy/gate-request.md`)

Nothing to change:

- The client uses only `POST /api/rooms` (no body) and `GET /ws?room=` on its **own origin**:
  - `https://<app>.fly.dev` → `wss://<app>.fly.dev/ws?room=…`;
  - no CORS, no new env vars, no new routes.
- The relay must keep serving the client from the same origin, which the gate request already
  says.
- `BRIMSTROKE_RELAY` is a native dev variable only.

## Follow-ups (not done)

1. **Relay rematch** (F1 backlog 3): after a relay match, Rematch shows the lobby, but the room
   cannot start again. Start is refused (`err.lobby.cannot_start`). Proto needs a
   return-to-lobby.
2. **Transport badge reads "0ms"** between `Welcome` and the first pong. `TransportState::Relay`
   has no "unknown" RTT (a ui type change), or the badge could wait for the first pong.
3. **Admin migration mid-match:** the room moves bots to the new admin, but `play::Match` fixes
   its local seats and bot drivers at `begin_match`. The departed host's bots stop being driven
   (the room's deadline forfeits them). Refresh them from `Session::owned_seats` on lobby
   changes.
4. **Reload in a relay room loses the seat:** the token is in `MemStorage`. Store it in
   `localStorage` (INT1 backlog 5) and pass it as `SessionConfig.token`.
5. **`?room=CODE` deep link** (what Copy Link produces) is not wired. `config.rs` logs it as an
   unknown option. It should open Join with the code filled in.
6. **`busy()` uses a quiet-window guess.** Per-request acknowledgements in proto would make
   walker waits exact.
7. **`SessionEvent::Draining`** is only logged; there is no UI for it.
8. **Neon:**
   - the kicked / lost-room toast id and copy;
   - an unclaimed LLM slot keeps "Map syncing to peers…" up and blocks Start until claimed or
     kicked (by design: the slot cannot acknowledge the level);
   - on localhost the HUD's "Reconnecting" lasts about 0.4 s.

## P5 (UI polish, branch `p5-polish`)

Author: P5 implementer (Gemini 4 Neon), 2026-12-11. No `pub` UI types or `UiQaId`s changed.

- **`badge.lobby.map_syncing` / `err.lobby.cannot_start`** (`crates/ui/src/model/lobby.rs`):
  `badge.lobby.map_syncing` now only renders when an owned seat (`s.owner.is_some()`) has
  `LevelAck::Pending`, so an unclaimed LLM Harness Slot no longer triggers it. When Start is
  blocked by an unclaimed LLM slot, `err.lobby.cannot_start` reads
  `"LLM Harness Slot is not ready (unclaimed)"`.
- **Latency badge** (`crates/client/src/play.rs`, `crates/ui/src/model/{lobby,hud}.rs`): uses
  `u16::MAX` as the unmeasured-RTT sentinel until the first pong arrives, rendering `"—"` instead
  of `"0ms"` for both relay and P2P in lobby and HUD.
- **Seat row wrapping** (`crates/client/src/ui_view/view.rs`): `[Token a1b2…9f0e]` and
  `[Copy Token]` are grouped in a non-wrapping sub-container so `Copy Token` never wraps alone.
- **LLM slot spellbook fallback** (`crates/ui/src/model/lobby.rs`): resolves `None` via
  `tables.default_spellbook` against `book_options()`, showing `"Preset: Ignis"` instead of
  `"Ignis"`.
- **Forfeit modal danger border** (`crates/client/src/ui_view/view.rs`): `frame_colors` matches
  `"forfeit.confirm"` rather than `"forfeit"`, removing the crimson border from **Cancel**.
- **QA-only HUD nodes** (`crates/client/src/ui_view/layout.rs`): added `hud.world.aim_arc`,
  `hud.aim.angle`, `hud.aim.power`, and `hud.selected_wand` to `layout::QA_ONLY` (aim is shown by
  the diegetic world-space arc in `juice::aim_arc`; wand selection is highlighted in brass on
  `btn.hud.wand.*`).
- **Callout style** (`crates/client/src/ui_view/view.rs`): `widget()` routes `hud.toast.callout`
  to `readout()`, rendering it with the Jacquard 12 / 36 px style and `noir.void` shadow.
- **Before/after screenshots:** `tests/out/p5/{before,after}/{lobby-llm-slot,match-hud,forfeit-modal}.png`.
