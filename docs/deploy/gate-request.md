# Original preview deploy request for the relay and static client

For the Concierge (`30835b7b-da59-470f-b618-5a079c710fbf`), per `docs/deploy-conventions.md`.
Prepared by T1 (Claude Opus 5.5), 2026-12-10, branch `t1-toolchain-deploy`. **Nothing has
been run against Fly**: no `fly`/`flyctl` command of any kind, no auth.

## Ask

OK to create **one** app in the operator's dedicated org and run the first deploy, followed by
the half-day Fly spike in "Open risks". The operator creates the app; `deploy/deploy.sh` never
creates apps and refuses to run without `--i-have-the-gate`.

## App layout: 1 app

One Fly app runs the relay binary, which also serves the static web client (tech §4.5):

| Path | What |
| :--- | :--- |
| `GET /`, hashed assets | trunk release build; `.br` siblings when the client accepts brotli; hashed names `immutable` |
| `POST /api/rooms` | create a room on this Machine |
| `GET /ws?room=<code>` | WebSocket; a join for a room a sibling owns answers `409` + `fly-replay: instance=<id>` |
| `GET /healthz` | liveness |
| `fly-local-6pn:8081/internal/owns` | private, sibling lookups over `<app>.internal` |

Rooms live in one Machine's memory; affinity is via `fly-replay`, no shared store. Default domain
`<app>.fly.dev`; native clients use `wss://<app>.fly.dev/ws?room=…` (TLS terminates at Fly; the
relay speaks plain `ws://` on 8080).

## Files

- `deploy/fly.toml` (as first requested; since then the relay stops itself, tech §4.5): region `sjc`; `auto_stop_machines = "stop"`, `auto_start_machines = true`,
  `min_machines_running = 0`; `shared-cpu-1x`, 256 MB; `force_https`; concurrency by
  connections (soft 1500, hard 2500); `kill_timeout = 300` so running matches drain on SIGTERM.
  No `app`, no org: both are parameters. No health checks configured (see risks).
- `deploy/Dockerfile`: `gcr.io/distroless/static-debian12:nonroot`; copies the prebuilt static
  relay and `dist/`; nothing compiled in the image; runs as `nonroot`.
- `deploy/deploy.sh --org ORG --app APP --token-path PATH --i-have-the-gate [--dry-run]`
  (or `FLY_ORG`, `FLY_APP`, `TOKEN_PATH`): refuses without the gate flag (exit 3); token must be
  a file outside the repo, mode `600`-style (no group/other bits); `FLY_API_TOKEN="$(cat …)"`
  is set for the `flyctl` process only, never the user-wide login; checks the app exists in the
  named org before `flyctl deploy deploy --app APP --config deploy/fly.toml --remote-only
  --strategy rolling`. `--dry-run` stages and prints the commands without reading the token.
- `scripts/stage-deploy.sh [--stage-only | --smoke]`: builds the artefacts in the Nix shell,
  builds the image, and with `--smoke` runs and checks it locally (below).

## Verification evidence (local, Docker 29.6.1 rootless, `rustc 1.97.1 (8bab26f4f 2026-07-14)`)

`scripts/stage-deploy.sh --smoke` (container limited to `--memory 256m --cpus 1`):

```
stage: relay 2.1M (ELF 64-bit LSB pie executable, x86-64, static-pie linked)
stage: client-9f20b04b4e472fc2_bg.wasm 26M, brotli 4.5M
stage: 33M staged in deploy/stage
image: artificers-relay:local 14M            # compressed content; 54.3 MB on disk
smoke: GET /healthz: 200
smoke: GET / status: 200
smoke: GET / content-type: text/html; charset=utf-8
smoke: GET /client-9f20b04b4e472fc2_bg.wasm content-type: application/wasm
smoke: GET /client-9f20b04b4e472fc2_bg.wasm content-encoding: br
smoke: GET /client-9f20b04b4e472fc2_bg.wasm cache-control: public, max-age=31536000, immutable
smoke: GET /client-9f20b04b4e472fc2_bg.wasm bytes (br): 4707107
smoke: GET /client-9f20b04b4e472fc2_bg.wasm bytes (identity): 26796934
smoke: GET /client-9f20b04b4e472fc2.js content-type: text/javascript; charset=utf-8
smoke: two WsNative clients (FakeSim) play a match through the container
external relay 127.0.0.1:18480: room JQA19J, 15 turns, outcome Some(Draw), 16 trail hashes agree
        PASS [   0.780s] (1/1) relay::e2e external_relay_two_players_converge
smoke: idle sample 752KiB / 256MiB mem, 0.05% cpu, 3 pids
smoke: idle sample 752KiB / 256MiB mem, 0.05% cpu, 3 pids
smoke: idle sample 752KiB / 256MiB mem, 0.04% cpu, 3 pids
smoke: ok
```

Also: `deploy/deploy.sh` without `--i-have-the-gate` exits 3 with the refusal; with a `644`
token file exits 2; `--dry-run` prints the command above. Multi-Machine routing (`fly-replay`
instance and elsewhere, draining) is covered locally by `scripts/relay-local.sh --smoke` and the
relay e2e tests with `relay dev-proxy` emulating Fly Proxy.

## Expected idle footprint

- Per running Machine: about **1 MB memory** (cgroup), **~0.05% CPU**, 3 threads, at idle after
  a match; the 256 MB `shared-cpu-1x` is sized for rooms, not the baseline.
- With `min_machines_running = 0` and `auto_stop = "stop"`, an idle app has **no running
  Machines**: only the stopped Machine's rootfs (image ~54 MB uncompressed) and the app itself.
- First load downloads ~4.5 MB (brotli wasm) plus small JS/HTML; cached `immutable` after that.

## Open risks (needs Fly spike after gate)

1. **`fly-replay` on a WebSocket upgrade:** the relay answers a join for a sibling's room with
   `409` + `fly-replay: instance=<id>` instead of upgrading. Fly's docs imply the proxy replays
   the upgrade request and it upgrades on the target; unconfirmed. Spike: two Machines, create on
   one, join through the proxy, confirm it lands on the owner.
2. **Health checks keeping a Machine awake:** none are configured. Confirm whether Fly's
   `http_service.checks` against `/healthz` count as traffic and block `auto_stop`; add them
   only if they do not.
3. **Open WebSockets as load** (answered 2026-12-22: it does stop them, tech §4.5)**:** confirm the proxy never auto-stops a Machine with live
   WebSockets but no new requests (a long turn), or matches would be cut mid-play.
4. **Sibling discovery** over `<app>.internal` and the `fly-local-6pn` listener; cold start from
   stopped to first byte (expect 1–2 s).
5. `kill_timeout = 300` with draining: confirm Fly honours it on rolling deploys so running
   matches finish; lobby-only rooms are dropped on drain (backlog).
