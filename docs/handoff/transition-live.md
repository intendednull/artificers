# Live Trial netcode: transition status (2026-12-21)

Handover from the Live Trial builder (Claude Opus) as Artificers moves to a new team. Local branches live in this
machine's clone; nothing listed under "Unfinished" has been pushed.

## Done (on `main` and deployed)

- `d45640f3`: relay `TCP_NODELAY`; the sequencer drains a standing input backlog and cuts a post-stall burst
  back (actions and button edges are always kept).
- `e499c890`: the client jitter buffer drains back to what jitter needs. The HUD shows "Syncing…", input delay
  and stutters. Measurement tooling: the in-process netem matrix and bracket, `artificers-cli live-probe`,
  `scripts/netem-live.sh` and `scripts/live-probe-remote.sh`.
- `95c33ae3`: early input. Key presses and arena clicks leave between rendered frames through the same
  per-seat `SentControls` as the frame (a1844d22). At 7 fps, click to the room's log fell from p50/p95
  69/164 ms to 15/31 ms (`live-netcode-options.md` §6).
- The map-capacity / spawn-cap slice was integrated by the lead into SIM 34 / PROTO 8.

## Unfinished

1. **Per-seat `LiveInput` allowance.** The operator approved it on 2026-12-21: 120/s per active seat a connection
   drives, burst 240, with the 60/s connection budget kept for everything else.
   - **Where:** commit `edb1a8ec` on branch `fix/live-input-rate` (worktree `../artificers-live-rate`), based
     on `8a149f84`. The same change is `9da251ce` on branch `ship/live-rate` (worktree `../artificers-respawn`).
   - **Tests:** `cargo nextest run -p proto --test live_input_rate` passes 7/7, and 6 of them fail on the
     old room.
   - **Before shipping:** the full local CI was started and stopped at the handover, so it has not passed.
     Also outstanding: a bounded rendered walk with bots and early input on, and waiting for main's
     previous deploy to finish green.
   - It changes no wire, PROTO or SIM version.
2. **Held-control regression watch.** Raised by the netcode researcher after a1844d22 and made a priority by
   the advisor. Not started.
   - **The risk:** held input is refreshed every 166 ms and the relay repeats it for 15 ticks (250 ms). So a
     TCP stall of more than about 85 ms after a refresh can drop a held walk to neutral, and a late release
     can run on.
   - **The ask:** measure both on netem at 0.75–2.5 % loss (the client netem harness in `play.rs`), and fix
     them if visible. Options: hold longer at the relay, or send the release edge redundantly.
3. **Relay per-match link metrics.** WIP commit `d13bc151` on branch `feat/relay-metrics` (worktree
   `../artificers-respawn`). Keep it local until the privacy review.
   - **Built:** the `proto::live_link` accumulator (per human seat: hash lag from a checkpoint's bundle to the
     seat's hash, counted time, input count, longest input gap). The relay logs one `live-metrics` line per
     finished match, with the edge region taken from `Fly-Region`. Tests: `live_link` unit and
     `tests/live_link_report.rs`.
   - **Agreed with the researcher, not yet done:**
     - a spike is a sample above median + 40 ms, reported as a spike fraction;
     - RTT comes from WebSocket ping/pong medians every 2 s, with the hash-lag offset as a fallback;
     - a diagnostic for the share of spikes during which uplink kept flowing;
     - netem calibration of X (1 % loss, 40 ms RTT) and X₀.₅ (0.5 %, 100 ms), using 120 s windows and a
       false-positive check on clean runs below 5 %;
     - the evaluator script: T1 = at least 25 % of seat-matches with spike fraction ≥ X; T2 = RTT ≥ 100 ms
       and spike fraction ≥ X₀.₅. RTT alone flags regional relays.
   - **Privacy:** report aggregates only. No names, book labels, IPs, room ids, or raw input or replay data.
4. **Deferred:** a browser A/B of early input against production, to be folded into the Android emulator
   suite. PROTO 9 stays reserved for tick-stamped inputs. A relay-walk patch (CPU throttle, an
   `early_input=0` A/B and a Feedback typing check) was kept outside the repo and is not on any branch.
