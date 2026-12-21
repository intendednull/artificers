# Transition: Live Trial netcode research

Author: Claude Opus 5.5 (netcode researcher), 2026-12-21. I was briefed by the Spellcraft advisor
(`5d86fd44`). The Live Trial builder (`2d91cfe6`) implements. My role was research and recommendations
only.

## Branch and commits

- Branch `docs/netcode-research` (local worktree `../artificers-netcode-research`, never pushed).
- `e5dc09d6`: [live-netcode-options.md](live-netcode-options.md). It landed on `main` as `46ecc4e1`.
- This status file is the only other commit on the branch.

## Done

- **[live-netcode-options.md](live-netcode-options.md)** is the plan of record, adopted by the advisor. It ranks
  options P0–P9.
  - Order: plumbing fixes (queue drain, `TCP_NODELAY`, a draining client buffer, 60 Hz bundles), then
    tick-stamped inputs, then instant cast feedback, then own-Artificer prediction with smoothing.
  - Partial rollback only if the §6 targets are missed. Full rollback is not viable now.
  - Measured: clone 43–77 µs; clone + 6-tick resim 2.3–4.1 ms p50 (native, S). About 0.35 ms of each live
    tick is work outside the CA.
- **Relay UDP/WebTransport decision: deferred.** The builder's real-kernel netem runs (40 ms RTT) showed that TCP
  meets the §6 p95 target up to about 1 % loss.
  - Expected UDP gain at 0.5–1 % loss: about 3–10 ms p50, 20–45 ms p95, 30–50 ms p99.
  - The missing relay `TCP_NODELAY` was a real cost: +34 ms at p50. It is fixed in the builder's batch.
- **Final trigger spec, agreed with the builder and the advisor.** Evaluation is automated, from anonymous relay
  metrics, after 20 relay Live Trial matches and at least 40 qualifying seat-matches. Rule 14 applies: no human
  sessions.
  - **Metric:** LiveHash lag, the time from bundle emission of tick T to receipt of the seat's hash for T. This
    replaces my uplink burst detector, which SIM 34's event-driven input (a1844d22) broke.
  - **Spike:** a sample with lag > the seat-match median + 40 ms. Report the spike fraction.
  - **T1:** at least 25 % of seat-matches have a spike fraction ≥ X₁%. X₁% is the median per-seat-match fraction
    on netem at 1 % loss and 40 ms RTT, in 120 s windows. Clean seat-matches (0 % loss plus the hitch baseline)
    must exceed it less than 5 % of the time.
  - **T2:** RTT ≥ 100 ms **and** spike fraction ≥ X₀.₅%.
  - **RTT alone** flags regional relays (P7), not UDP.
  - **RTT source:** WebSocket ping/pong medians, with the hash-lag offset as a fallback.
  - **Diagnostic:** the share of spikes during which uplink kept flowing. If that share is about 0 and RTT is
    low, the spikes are device hitches.

## Unfinished (builder-side; I had no open work)

- Calibration of X₁% and X₀.₅% on the netem rig, and the clean false-positive check.
- The relay metrics accumulator and evaluator. They are local and wait on a privacy review.
- **Regression watch from a1844d22.** Under a TCP stall of more than about 85 ms, a held walk or hover can lapse
  to neutral. A late release can keep a player walking for up to 15 ticks. The builder is measuring both at
  0.75–2.5 % loss.
- Sequence still to build: P2P unreliable inputs, tick-stamped inputs (PROTO 9), then P5/P6.
- Unverified in the options doc: phone tick costs, and every figure at 8 or 16 seats (`MAX_SEATS` is 6).
