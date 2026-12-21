# Artificers lead handoff · 21 December 2026

**Start on the local branch `feat/live-lethal-tide`.** The operator paused work for the team transfer. This branch contains the two approved changes together and all four worker reports. Production is one release behind it. No one is running a deployment or an optimization pass. Leave the existing worktrees in place.

## What is live

- [Browser](https://artificers.fly.dev) and `origin/main` were at `8a149f84` when checked. [Deploy 50885227965](https://github.com/intendednull/artificers/actions/runs/50885227965) succeeded. This is SIM 34 / PROTO 8, including early input at `95c33ae3`. The live game still uses SIM 34's 12-second finish and connection-wide input limit.
- [Desktop v0.34.0](https://github.com/intendednull/artificers/releases/tag/v0.34.0) is published at `c499989c` with four archives and checksums. It is a local preview. Saves last for the session, public rooms require the browser, and native clipboard and automatic updates are unavailable.
- **v0.35.0 is local, untagged and undeployed.** From the main checkout, run `git worktree list` to locate `feat/live-lethal-tide` (worktree basename `artificers-spellcraft-ready`). A fresh clone lacks these local branches. Inspect `git log --oneline 8a149f84..feat/live-lethal-tide`. The main checkout remains at the deployed commit.

## Release candidate

1. `edb1a8ec` gives each active seat 120 valid LiveInput messages/s with burst 240. Other traffic retains 60/s per connection. Keep the coalesced 166 ms hold refresh and early sends. This commit is already an ancestor of the candidate.
2. `c1cb9961` changes SIM to 35 and retains PROTO 8. [Final tide](live-trial.md#full-tide-regression-sim-35) burns through cover and spawn shields after the last rise. Lives and respawn windows stay intact. Simultaneous final deaths draw. This replaces the standings calculation. The full arena glows, burn numbers remain visible and the UI warns players. The ordinary tide schedule and disabled setting stay unchanged.
3. The following four commits copy only the worker notes. Their original branch names and commits are below. These are snapshots taken before integration. This handoff supersedes their earlier sequencing and test status.

| Track and report | Local branch and original status commit | Worktree basename and outstanding work |
| --- | --- | --- |
| [Design](transition-advisor.md) | `docs/advisor-handoff` · `a11b43a7` | `artificers-advisor-handoff` · SIM 35 sustain tests and bounds now included |
| [Live Trial](transition-live.md) | `fix/live-input-rate` · `9070c45f` | `artificers-live-rate` · use the integrated allowance once |
| [Netcode research](transition-netcode.md) | `docs/netcode-research` · `74f93252` | `artificers-netcode-research` · [plan](live-netcode-options.md) already on main |
| [Performance](transition-performance.md) | `feat/sim-perf-headline` · `6d74d39f` | `artificers-sim-perf` · keep gas shortcut `7f99f485` separate until after the release |

The `artificers-respawn` checkout holds `ship/live-rate` at `9da251ce`, a duplicate of the allowance. Leave it alone. Draft metrics are on `feat/relay-metrics` at `d13bc151`. Older feature worktrees include historical QA and cherry-picked changes. Use `git worktree list` and `git branch --contains <sha>` before considering any merge. The four workers have stopped.

## Finish and verify

Read [AGENTS.md](../../AGENTS.md) and [current status](../status.md) first. Use the Nix flake. Check `uptime` before builds, aim below 12 one-minute load and keep jobs low. Set ARTIFICERS_NO_AUDIO=1 for native tests. The host has speakers. The supplied walker mutes Chromium. Never run an audible test. Run each check below from the candidate root as capacity allows.

```sh
nix develop -c rustc --version
nix develop -c cargo test -p sim --lib final_tide
nix develop -c cargo test -p content --test live_full_tide --test enhancement_extremes
nix develop -c cargo nextest run -p proto --test live_input_rate
nix develop -c env CI_JOBS=2 NEXTEST_TEST_THREADS=2 CI_WEB_RELEASE=1 scripts/ci.sh
nix develop -c node scripts/ui-walk.mjs --e2e --final-tide --size 1280x720
nix develop -c node scripts/ui-walk.mjs --e2e --live
nix develop -c node scripts/ui-walk.mjs --p2p --live
```

**Evidence at transfer.** On rustc 1.97.1, the combined candidate passed 27 targeted tests, including the six final-tide sim tests, both Gallows tests, HUD and score checks and all 12 combinations of extreme fields and charges. Gallows ended at tick 12,511 with identical restore events. With Sudden Death off it stayed playable through 27,000 ticks. The dry stress fixture reached the 46 s Live bound with Cleanse and hover. All seven rate tests passed both separately and in the combined run, including one host with five bots spamming casts. All three recorded replay checkpoint trails were unchanged (49, 66, 100). The reaction map regenerated and checked. The client all-targets check, formatting, license audit and JavaScript syntax checks passed. Clippy passed with warnings denied on all native targets of sim, client, content, ui and proto.

Reproduce the filtered run from the flake with
`cargo nextest run --locked -p client -p ui -p sim -p proto -p content --test-threads 2 -E "test(tide) | test(early_live) | test(live_control) | test(live_input) | test(we[s]l) | test(shader) | test(six_seat) | binary(live_input_rate)"`.
The summary was `27 tests run: 27 passed, 1224 skipped`. A passing Rust compile does not prove that the GPU accepts the shader.

**Still required before shipping.** Run full CI and the rendered checks above on the combined branch. The builder stopped a separate CI run at transfer. The new two-client final-tide walk is unverified. It needs a local relay and over three minutes to reach the ceiling. Clear any RELAY_ORIGIN override and avoid a stale relay serving an older dist. Check desktop and reduced-flash phone contrast, banner, visible HP loss, respawn UI, terminal roster and matching hashes. Also verify bots with early input enabled and the ordinary reconnect pick. Record any failure in [known issues](../playtest/known-issues.md) with a reproducible test. The full gate covers the restore fuzzer, native/WASI determinism, release web build and size. `nix develop .#headless` with `CI_HEADLESS=1` skips the client.

## Publication sequence

1. Follow [deploy conventions](../deploy-conventions.md) and [the workflow](../../.github/workflows/deploy.yml). Fetch first. Preserve concurrent changes and run checks on the integrated tree. From the main checkout fast-forward when possible. Inspect the intended range, run `scripts/license-audit.sh --check` and `gitleaks git --log-opts=origin/main..main --redact` immediately before pushing main. Keep feature branches local. Every main push deploys.
2. Verify the exact deployed SHA, health, client and a browser smoke. Report live status to the operator. Tag that verified commit `v0.35.0` only after deployment. [Native CI](../../.github/workflows/native.yml) creates a draft. Verify platform determinism, four archive contents and SHA256SUMS, test the packaged client muted, and keep the [v0.34.0 limitations](https://github.com/intendednull/artificers/releases/tag/v0.34.0) in the notes. Publish and verify public downloads. The [native spec](native-spec.md) includes planned capabilities.
3. Never commit private paths, credentials, player feedback or relay tokens. Use [feedback triage](feedback.md), a reader file by path and paraphrased short IDs. Player-data and auth changes need critical review.

## Priorities after release

No operator decision is blocking this candidate. The two limits and the lethal finish are settled. Keep [the workshop design](../emitter-spellcraft.md) and [the shared cooldown curve](../spell-cooldowns.md) ahead of historical slot and tier descriptions. Request operator input before renaming game terms, incurring costs or changing privacy scope. Keep measurements automated.

- Check the held-input gap under packet loss, then review draft aggregate metrics for privacy before rollout. PROTO 9 is reserved for tick-stamped inputs. Transport changes depend on measurements. See [netcode options](live-netcode-options.md).
- Rebase the gas shortcut alone after the tag. Repeat full-tide parity, map extremes and native/WASI comparisons. [Performance notes](transition-performance.md) explain why fewer instructions do not establish a faster browser p99. No further benchmarking ran as part of this transfer.
- Seven equal shortcuts share 100 points. Preserve the operator's preference for spectacle and tune through base stats and enhancements. [Reaction step 3](../element-reactions.md) and automated Android coverage are future work.
- Use the [coverage map](../playtest/coverage-map.md), [scripted seats](../../scripts/playtest/CONTROLS.md), [playtest guide](../playtest/llm-playtest.md) and [league runner](../../playtests/league/README.md). The model drafts builds and scripts offline. Gameplay uses deterministic scripts. Keep scored rounds deferred and starter books authored. Historical scores belong to their original SIM.
