# First Fly deploy and post-deploy spike (2026-12-12)

> Historical record. Preview hostnames use reserved example domains.

**URL:** https://preview-one.example. App `<original-app>`, org `<org>`, region `sjc`, own network. Deployed from main
`5509e66` at about 01:44 UTC with `deploy/deploy.sh --org <org> --app <original-app> --token-path <app-pinned token
path> --i-have-the-gate`. The token moved only as a file path. The user-wide flyctl login was not used, and no other
app was touched.

## Gate evidence (all before the deploy)
- Integration 2 fully merged: I2a relay rooms, I2b + I2b-2 P2P, I2c `artificers-cli join`. P5 polish merged as well.
- Full CI, browser walk A–F (332/332 ids, 0 layout findings, 0 console errors) and real-relay Suite B all passed on
  code identical to `5509e66`.
- Neon visual GO on the relay screens and the P2P screens.
- `scripts/stage-deploy.sh --smoke` green on `5509e66`, built under `~/.cache/artificers-target/deploy`:
  - image 54.6 MB (14 MB compressed); static-pie relay 2.1 MB; wasm 26 MB (4.6 MB brotli);
  - a two-client match through the container;
  - idle 752 KiB and 0.04 % CPU.
- Read-only token check: `flyctl status --app <original-app>` reported org `<org>` and 0 Machines.

## Deploy fixes
1. **Image build.** The app-pinned token gets `401` from Fly's org-level Depot builder. `deploy.sh` now uses
   `--local-only`: rootless Docker builds the image (it only COPYs pre-built artefacts) and pushes it to
   `registry.fly.io/<original-app>` (commit 9522154).
2. **Public IPs.** flyctl failed to allocate them on the first deploy ("org_slug is only supported with private_v6"),
   so they were allocated by hand: a **shared** IPv4 `66.241.124.17` (free) and an IPv6 `2a09:8280:1::24e:b15:0`
   (free). No dedicated IPv4 was allocated, since that one is paid.

## Spike results
| Check | Result |
| :--- | :--- |
| Serving | `/healthz` 200; `/` 200 text/html; wasm `application/wasm`, `content-encoding: br`, 4.7 MB, `cache-control: public, max-age=31536000, immutable` |
| 2 Machines + 6PN sibling discovery | flyctl created 2 Machines in sjc. Both log `relay: proto 2 … siblings FlyDns { app: "<original-app>", port: 8081 }` |
| fly-replay of WS joins across Machines | WS upgrades forced to either Machine with `fly-force-instance-id` return 101. With **both** Machines started, 6/6 second clients (`artificers-cli join wss://`, joining a room that already had one client) were welcomed into seat 2 of that room. **Strong but indirect evidence:** the relay doesn't log which Machine served a connection. |
| Browser two-page relay e2e against Fly (`RELAY_ORIGIN=https://preview-one.example CHROME_HOST_RULES="MAP preview-one.example 66.241.124.17" node scripts/ui-walk.mjs --e2e`) | **3/4 pass.** The 3 passes: guest joins; guest socket dropped mid-match reconnects at ~200 ms RTT; same outcome and final turn hash on both pages; 0 console errors. **The 1 failure was the very first run after deploy:** the guest stayed in `modal.lobby_join` past the 20 s timeout. Not reproduced since. Suspect a cold first sibling lookup on a fresh Machine. Open. |
| Native TLS `artificers-cli join wss://preview-one.example` | Welcomed, seat 1, RTT 21 ms. A fully native match isn't possible yet: `artificers-cli host` creates rooms over plain http only (I2c follow-up). |
| auto_stop with open WebSockets | **Corrected 2026-12-22: open sockets do not protect a Machine.** The test was too short to show it. With two awake, the proxy stops one every few minutes, even in mid-match (tech §4.5). At the time: Machines stayed up while matches and sockets were open. The idle proxy autostops: "excess capacity, autostopping … 1 out of 2 machines left running" (01:52) and "0 out of 1 machines left running" (02:15). The relay logs `drained, exiting` and exits 0. **Scale to zero confirmed.** |
| Cold start from zero | First `/healthz` 0.81 s, then ~0.08 s. Proxy log: "machine started in 741 ms … reachable in 8 ms". |
| `kill_timeout` drain | `flyctl machine stop` on both Machines during a live match. The Machine with the match logged `draining (1 rooms, 1 mid-match)`, stayed in `stopping`, and exited 0 once the match ended. The other (0 mid-match) exited at once. **Limitation:** the test also dropped the guest's socket during the drain. Fly's proxy won't route to a stopping Machine, so the reconnect went to a freshly started Machine with no room; the guest lost its seat after the leave grace and the host won by forfeit. In practice, a player whose connection blips during a deploy drain loses that match. Tech §4.5 "room resurrection" is the planned fix. |
| Idle footprint | Stopped Machines use no CPU or RAM (rootfs only: 54.6 MB image). A running idle relay measured 752 KiB RSS and 0.04 % CPU in the local container. |

## Notes
- This host's local resolver cache (nscd) held NXDOMAIN for `preview-one.example` for ~1 h after the
  first lookup, which happened before the IPs existed. Public resolvers answered at once. Tests used Chromium
  `--host-resolver-rules`, and a rootless `unshare -rm` namespace with its own resolv.conf and nscd bypassed for
  `artificers-cli join`. System DNS was not changed.
- `scripts/relay-e2e.mjs` waits forever for the guest's post-match screen when the guest has lost its seat. It
  needs an overall timeout (follow-up).

## Deploy #3 (2026-12-12 04:15 UTC): H1 room handoff, proven live
Built from `c31f9b5`. Its code is identical to the locally verified `28f802e`; main already carried PI1
contracts by then. Deployed with zero live rooms: the operator's room ended at 04:12. The new pre-deploy step
started both Machines.
- **fly-replay, direct proof:**
  - `relay: join machine=8e720da7030158 room=YMT3FP outcome=replayed target=857591c431e498 (fly-replay)`;
  - then `machine=857591c431e498 … outcome=welcomed via=fly-replay`.
- **Native match on Fly:** `artificers-cli host https://…` + `artificers-cli join wss://…` finished with identical logs (final
  `be6807a4ddd139e8`).
- **Live handoff during a rolling deploy:** a two-browser match ran (`RELAY_ORIGIN=https://<app>.fly.dev node
  scripts/ui-walk.mjs --e2e --full`) while a second rolling deploy of the same build went out.
  - 04:17:55 `857591…: draining (1 rooms, 1 mid-match)`;
  - 04:18:03 `8e720…: handoff … outcome=adopted`, `857591…: outcome=handed_off`, `drained, exiting`; both clients
    `welcomed` again;
  - 04:18:38 the reverse handoff, `8e720…` → the fresh `857591…`; both clients `welcomed` again.
  - The match finished **30 turns, a draw, the same final hash `f150ebe6f99630ba` on both pages**, tick 12732.
    Host reconnects 2, guest 3 (two handoffs plus the scripted mid-match drop). 0 console errors.
- **Token scan of `flyctl logs`:** the only 32+ hex strings are `sha256:` image digests (6/6).
- **Autostop back to 0:** at 04:25:01 and 04:25:22 the proxy logged "excess capacity, autostopping" ("0 out of 1
  machines left running"); both relays logged `drained, exiting`.
- So deploys no longer end live matches. The `kill_timeout` limit no longer applies while a sibling is running.

## Deploy #4 (2026-12-12 ~07:10 UTC): Playtest Iteration 1
Built from `a774d75` (U1, M1, C4, U2, CLIP; SIM_VERSION 11, PROTO_VERSION 3). Deployed with zero live rooms (both
Machines stopped since 04:25). Gate: full CI, walk A–F (337/337 ids, 0 layout findings, 0 console errors), relay
Suite B, relay e2e with page reload, real-clipboard P2P e2e, Neon GO on every unit; `stage-deploy --smoke` green
(image 55.1 MB / 14 MB compressed, wasm 26 MB / 4.6 MB brotli, idle 780 KiB, 0.04 % CPU).
- Rolling deploy over both Machines; `/healthz` 200; `/` serves `client-22558ca97a08c8b5_bg.wasm`; relays log
  `proto 3`.
- **Two-browser e2e against the live app** (`RELAY_ORIGIN=https://<app>.fly.dev node scripts/ui-walk.mjs --e2e`):
  guest WS drop reconnected (Relay 111 ms); **guest page reload mid-match at turn 4 auto-rejoined from
  localStorage and caught up in 17.8 s**; both pages finished with the same outcome and final hash
  `6bc6f54993ebbd64`; 0 console errors.
- Log scan: no 32+ hex strings other than `sha256:` digests.

## First deploy of the second preview (2026-12-12 ~05:05 local)
New Fly app `<second-app>` (https://preview-two.example), its own app-pinned token passed by path; the original preview
app is retired by the Concierge (no redirector, operator decision). Built from main `915e451`: PI1 + Q4F (SIM 12) +
Mobile Landscape (Mob-1/2/3). `stage-deploy --smoke` green first: wasm 4.62 MB brotli (budget 5 MB), image 55.7 MB
(14 MB compressed), a two-client match through the container, idle 784 KiB / 0.03 % CPU.
- `deploy.sh` created two Machines in sjc. flyctl again failed to allocate public IPs on a first deploy, so a free
  **shared** IPv4 and an IPv6 were allocated by hand (no paid dedicated IPv4).
- Live: `/healthz` 200 over normal DNS; `/` serves `client-27421b698f5dd9db_bg.wasm` (4,843,356 B, `br`); both
  relays log `proto 3` with their Machine ids.
- **Cross-Machine joins, direct proof:** `relay: join machine=8dd9e2fe… room=A1J9FS outcome=replayed
  target=8410e0f2… (fly-replay)` then `machine=8410e0f2… outcome=welcomed via=fly-replay` (3 such pairs).
- **Two-browser e2e against the live app** (`RELAY_ORIGIN=https://<app>.fly.dev node scripts/ui-walk.mjs --e2e`):
  WS drop + reconnect; guest away 60 s while the host advanced turns 20–25 by forfeit, guest resumed in 8.7 s with
  its seat; WebGL context loss → "Reload & Rejoin" → rejoined and caught up in 18.9 s; both pages finished with
  the same outcome and final hash `0613960772d10053` (29 hashes); 0 console errors.
- Log token scan: no 32+ hex strings other than `sha256:` digests.
- **Scale to zero:** at 13:14:39Z and 13:14:51Z the proxy logged "excess capacity, autostopping" ("1 out of 2", then
  "0 out of 1 machines left running"); both relays logged `drained, exiting`; both Machines `stopped`.
