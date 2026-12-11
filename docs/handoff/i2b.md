# Handoff: I2b P2P WebRTC fallback, phase 1 (branch `i2b-p2p-webrtc`)

Author: I2b implementer (Claude Opus 5.5), 2026-12-11. Scope: net crate + browser proof; no
client wiring (phase 2, after I2a merges).

## What exists
- **`net::signal`** (pure, all targets): invite / answer codes. A code is the non-boilerplate
  part of a data-channel SDP (mid, ICE ufrag/pwd, sha-256 fingerprint, DTLS setup, SCTP port,
  max-message-size, up to 12 UDP component-1 candidates: IPv4, IPv6, Chrome mDNS `<uuid>.local`
  packed to 16 bytes, or a host name) plus the invite id and the room code, packed as bytes,
  Fletcher-16 checked, unpadded base64url: `bsp1-invite-…` / `bsp1-answer-…` (same prefixes as
  the D1 stub). `SdpCore::to_sdp` rebuilds a minimal SDP. A LAN invite is ~134 characters, an
  answer ~126. Decoding ignores whitespace and anything before `bsp1-` (so a whole
  `…/#p2p=bsp1-invite-…&x` link or a chat-wrapped paste works), refuses wrong kind, truncation,
  bad checksum, unknown versions and any field that could inject SDP lines. Never panics
  (3 000 mutated codes in a test).
- **`net::RtcWeb`** (wasm32): `Transport` over one pre-negotiated (`negotiated: true, id: 0`),
  reliable, ordered data channel; non-trickle (the code is made at ICE gathering `complete`).
  Host: `RtcWeb::offer(cfg, id, room)` → `local_code()` → `accept(answer)`. Guest:
  `RtcWeb::answer(cfg, invite)` → `(link, room)` → `local_code()`. `is_open()` peeks without
  consuming `Open`; `finish_gathering()` makes the code from what is gathered so far (for a STUN
  server that never answers). `connectionstatechange = failed` → `Closed(Error("ice failed"))`.
  Callbacks hold only a `Weak`; drop/`close` detaches everything.
- **`RtcConfig { stun: Vec<String> }`**: default empty (host candidates only: same machine / LAN).
  `RtcConfig::public()` = `PUBLIC_STUN` (`stun:stun.l.google.com:19302`). No TURN (tech §4.6).
- **`net::P2pHost`** (wasm32): `RoomHost<Box<dyn Transport>>` running `RoomCore`
  (`RoomKind::P2pHost`) over the host's own `Loopback` seat (returned by `P2pHost::new`) and one
  `RtcWeb` per guest: star topology, the relay's sequencer (D4). Guests stay *pending* until their
  channel opens, so failures surface as events: `pump(now) -> Vec<HostEvent>` with
  `Invite { id, code }`, `GuestConnected { id }`, `GuestFailed { id, why }`. `invite()` (≤ 8
  pending, `HostError::Busy`), `accept(answer)` (`HostError::InvalidAnswer`), `cancel(id)`,
  `finish_gathering()`. Dropping it closes every link (the match ends if the host leaves).
- **`impl Transport for Box<T: Transport + ?Sized>`** (mixed transports behind one `RoomHost`).
- **Proof:** `crates/net/examples/p2p_proof.rs` (wasm-bindgen cdylib, not in the client) +
  `scripts/p2p-proof.sh` (build, `wasm-bindgen --target web`) + `scripts/p2p-proof.mjs` (CDP, no
  npm). Two Chromium tabs: malformed invite/answer refused; offer → answer → connected; both in
  the lobby with 2 seats, `Badge::P2p`; ready, start; `FakeSim` match (20 turns) to the same
  hash trail and outcome in both tabs; then a fresh pair where the host tab closes in the lobby
  and the guest leaves `Lobby`. ~14 s in the browser, ~18 s with an incremental build. Runs in
  `scripts/ci.sh` full mode (needs the default shell); `CI_HEADLESS` prints a skip line. Both
  modes now run `cargo clippy -p net --target wasm32-unknown-unknown --all-targets`.

## Run it
- `nix develop .#headless -c cargo nextest run -p net` (signal codec tests are native).
- `scripts/p2p-proof.sh` (plain-IP host candidates, as CI), `--mdns` (Chrome's default mDNS
  candidates; passes here), `--stun stun:stun.l.google.com:19302` (needs internet), `--verbose`.

## Deviations to confirm
1. **Tech §4.6 says "deflated"**: codes are packed SDP essentials instead (smaller than
   deflated SDP, no compression dependency; `miniz_oxide` is not on `net`'s allow-list). Fable.
2. **STUN default**: tech §4.6 says "defaulting to public servers"; my brief said none for
   LAN/localhost. `RtcConfig::default()` is empty; phase 2 should pick the client default
   (recommend `RtcConfig::public()` in the client, empty in tests). Fable/PM.

## Phase 2: client wiring (against `ui` P2P effects and modals)
All in the browser shell's `RoomService`; the UI model and its ids need no change.
- **Create (`btn.create.p2p_host`)**: `UiEffect::CreateRoom { transport: RoomTransport::P2pHost }`
  → `P2pHost::new(room, rtc, crypto_entropy)`, then the host player's
  `Session::new(cfg(kind = TransportKind::P2p), once(loopback), factory)`; `Welcome` →
  `UiAction::RoomJoined`, then `UiAction::Transport(TransportState::P2p { rtt_ms })` from
  `session.rtt()`. Room code: any `[A-Z0-9]` string (the D1 stub shows `P2PH05`;
  `badge.lobby.room_code` shows `P2P HOST`). Entropy: `crypto.getRandomValues` (web-sys
  `Crypto` + `Window` features on `client`, a dependency change for the PM).
- **`btn.p2p.generate_invite`** → `P2pOp::GenerateInvite` → `host.invite()`; the code arrives
  asynchronously as `HostEvent::Invite` → `UiAction::P2p(P2pEvent::Invite(link))` where `link` is
  `{origin}/#p2p={code}` (fragment: never sent to a server). `Busy` or a full lobby (6 seats) →
  keep the button disabled. With STUN configured, call `host.finish_gathering()` ~3 s after
  the invite so a dead STUN server cannot hold the code back.
- **`btn.p2p.accept_answer`** → `P2pOp::AcceptAnswer(s)` → `host.accept(&s)`;
  `Err(InvalidAnswer)` → `P2pEvent::Failed(P2pError::InvalidAnswer)`; later
  `HostEvent::GuestFailed` → `Failed(IceFailed)`; `GuestConnected` needs no action (the lobby
  change arrives through the host's `Session` as `LobbyChanged`).
- **Guest (`modal.p2p_join`)**: `P2pOp::GenerateAnswer { invite, name }` →
  `RtcWeb::answer(&rtc, &invite)`; `Err` → `Failed(InvalidInvite)`; poll `local_code()` →
  `P2pEvent::Answer(code)`. **Create the guest `Session` only when `link.is_open()`** (room from
  the invite, `name`, `TransportKind::P2p`): the copy-paste can take longer than the Session's
  8 s no-`Welcome` timeout. `Welcome` → `RoomJoined` (`badge.p2p.handshake_state` →
  `Connected`). `P2pOp::Abort` → drop the link. ICE failure before open: `local_code()` is
  `Some(Err)` or the link's `poll` yields `Closed` → `Failed(IceFailed)`. Auto-fill from
  `?p2p=` / `#p2p=`: pass the whole URL to `RtcWeb::answer`; it finds the code.
- **Host leaves (`toast.lobby.host_left`)**: today the guest's `Session` treats the dead link as
  a drop: `Reconnecting` after the 8 s silence rule (the proof saw 8.0 s: closing a tab does not
  fire the peer's `onclose` promptly), then `Failed(GaveUp)` after 30 s. Phase 2 needs, in `net`
  `Session`, a P2P rule: kind `P2p` never reconnects; losing the link ends with a distinct
  failure (e.g. `Failure::HostLeft`, a pub `net` type change via the PM) that the shell maps to
  `toast.lobby.host_left` + `screen.title`. The host tab should also `close()` its links in
  `pagehide`/`beforeunload` so guests learn at once instead of after 8 s.
- **Host tab in the background**: the room lives in the host's frame loop. Bevy's web loop runs
  on `requestAnimationFrame`, which stops in hidden tabs, and timers there are throttled to 1 Hz
  (then once a minute after 5 min). Pump `P2pHost` (and the host's `Session`) from a
  `setInterval` as well, and show a "keep this tab visible" hint; a hidden host otherwise stalls
  every guest's turn deadline.
- `LoopbackRooms`' scripted P2P paths in `ui::shell` stay as the headless stand-in; suite B keeps
  passing because the prefixes match.

## Follow-ups (not done)
1. `Session` P2P rule and `Failure::HostLeft` (above).
2. Host `pagehide` close and background pumping (above).
3. The proof uses `FakeSim`; a real-`Sim` P2P match is covered once the client is wired (UI suite).
4. `--stun` with a public server was not run here (no external network test in CI by design).
5. Firefox interop not tested (the flake ships Chromium only); the rebuilt SDP follows the
   JSEP data-channel form both browsers emit.
6. Relay-assisted signaling (tech §4.6 "optimisation") not started.
