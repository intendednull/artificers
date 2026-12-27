# Fly.io deploy conventions

Source: the Concierge (`30835b7b-da59-470f-b618-5a079c710fbf`), relayed by the project lead on
2026-12-10. These apply from day one.

- **Parameterize org and app names** through env vars or script args. Never hardcode the org slug:
  the operator creates a dedicated org for this project.
- **Region:** `sjc`.
- **Scale to zero:** the relay exits by itself when idle (`RELAY_IDLE_EXIT_SECS`), with
  `auto_stop_machines = "off"`, `auto_start_machines = true` and `min_machines_running = 0`. Fly's own auto stop
  cut running matches (tech §4.5), so don't turn it back on.
- **Domain:** default `<app>.fly.dev` for now.
- **Horizontal relay:** room affinity via the `fly-replay` header, or a room-to-machine mapping
  if rooms live in one machine's memory.
- **Credentials:** never use the user-wide `flyctl` login. Deploy scripts take a `TOKEN_PATH`
  file path (`FLY_API_TOKEN="$(cat "$TOKEN_PATH")"`); never embed token values anywhere. Never
  touch other apps or orgs.
- **Deploy gate:** build and verify locally first. **No `fly apps create`, `fly launch` or
  `fly deploy`** until the Concierge has received the app layout (1 app or 2), `fly.toml`,
  `Dockerfile`, verification evidence and the expected idle footprint, and the operator has OKed
  the first deploy.
- **Rollout (operator, 2026-12-12):** the previous app passed its first-deploy gate. After its first
  deploy (a quick smoke + cross-Machine join check, as evidence for retiring the old app), ship freely and
  iterate: no zero-live-rooms gate and no long post-deploy verification. Credentials, app scope, gitleaks and
  the critical security review for player-data/auth code still apply.
- **Every client release runs the full suites** on the shipped web build (`--cargo-profile web`):
  `node scripts/full-suites.mjs --out DIR` ([how](../tests/ui/README.md#browser-walker)). A chosen set of walks is not
  enough: from 19 to 22 December 2026 the map editor pushed the Feedback button off the page for anyone in a party, and
  only the full desktop suites looked there.
- **Heavy builds:** local WASM/Docker builds are fine; offload via `fly-dispatch` if the box's
  load is high (keep 1-min load under ~12).

## Commit credit

Credit each commit to the actual model of the session that wrote it (check
`runtimeInfo.model`): `gemini-4-neon`, `claude-opus-5-5`, `claude-fable-5-2`, and so on.
