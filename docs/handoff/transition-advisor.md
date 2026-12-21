# Spellcraft advisor: transition status

The operator appointed an Opus advisor on 2026-12-20. Its job was to hold the emitter Spellcraft work to the operator's design, keep the design docs current, review pushes and relay operator rulings to the other agents. This file records where that work stands at the handover to the new team, as of `main` at `8a149f84`. The advisor made no code changes beyond the feedback tool listed below.

## Done

* **Design docs.**
  * [`emitter-spellcraft.md`](../emitter-spellcraft.md) now covers:
    * the library principles;
    * the roster and its status;
    * the approved additions (Carry, Warp, Split, When Near, On Expire, Sticky, seconds-based Fuse);
    * the operator's rulings;
    * the acceptance checks and their evidence.
  * [`element-reactions.md`](../element-reactions.md) defines element families by phase, reaction verbs and the generated reaction map. Steps 1 and 2 have shipped. Step 3, the new ladder reactions, is deferred.
* **Audits.** SIM 28 through SIM 34 were checked against the design, with no open departures.
* **Critical review of player-entered spell labels**, as rule 7 requires. Two independent reads were done. R1 (legacy book names were dropped on load) and R2 (worst-case roster frame size) were fixed in `0676301c`, and S1–S5 were resolved. The outcome is recorded in the QA ledger.
* **Feedback tooling.** `scripts/feedback-inbox.py` gained `--list`, `--json`, `--since`, `--kind`, `--unseen` and `--mark-seen`, and [`feedback.md`](feedback.md) gained a triage workflow (`34d9188b`). All 49 notes were routed, and the private seen list shows 0 unseen.
* **Live netcode plan, adopted** from [`live-netcode-options.md`](live-netcode-options.md):
  1. plumbing: queue drain and client buffer drain, both shipped;
  2. early input sent between frames, shipped;
  3. tick-stamped inputs, then prediction of the player's own Artificer.

  Full rollback is shelved. A UDP relay or regional relays will be decided automatically from relay metrics.
* **Rule 14** in AGENTS.md: measurements must not need a human in the loop.

## Operator rulings to keep

* The point budget is the only cap on enhancements. Engine limits exist only for correctness, are shown as **max**, and are raised by optimization. Book points may later become a match setting.
* Element is the only way to choose a substance, and the old recipes did not need to survive the redesign.
* Power keeps its name. Ask the operator before renaming anything. The approved renames were At Peak, Fuse Short/Long, Seek, Blink, When Near and Cooldown −1.
* Cooldown follows the shared curve for both modes, from a spell's full shown price, with Cooldown −1 removing 5 s per level.
* Live Trial:
  * pick-anywhere respawn;
  * 4 lives;
  * cooldowns keep counting through a knockout;
  * 120 LiveInput messages per second per active seat, with the 60/s budget kept for each connection;
  * after the tide fills the map it stays lethal and visibly dangerous until one team survives (SIM 35).
* Go with the recommended option and automate measurements. Still ask the operator about money, security or player data, irreversible actions, machine changes and renames.

## Unfinished at handover

* **SIM 35 (Astra), the lethal final tide.** The advisor asked for:
  * a test with the strongest healing or sustain build, so the 46 s Live bound holds;
  * a stated turn-mode bound;
  * a visibly lethal tide: a banner, a distinct fluid state and burn ticks, with reduced-flash variants.
* **Live Trial builder.**
  * The per-seat input allowance is ready as `edb1a8ec`, not yet pushed.
  * A netem check for the 166 ms held-input refresh is pending: a held walk lapsing, or a released walk running on, under loss.
  * The relay per-match metrics are next. They use the LiveHash-lag spike triggers the researcher agreed, and decide automatically between UDP, regional relays or deferring.
  * After that come tick-stamped inputs (PROTO 9), then local prediction.
* **Sim performance optimizer.**
  * Gas (3), the all-zero vapor shortcut, is awaiting Astra's review.
  * One more behaviour-identical CA increment is planned for the peak flood ticks. The wasm L Flood p99 is still 21–24 ms, above one frame.
* **Not started.**
  * An Android emulator suite on a Fly Sprite. The operator accepted the SDK licence.
  * Element reactions step 3.

## Branch and commit

This file is the only change on branch `docs/advisor-handoff`, based on `origin/main` at `8a149f84`. It is committed locally and not pushed.
