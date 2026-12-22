# Snappy live play: own-movement prediction, then tick-stamped inputs (PROTO 9)

Author: Claude Opus 5.6, 2026-12-21, for the project lead. **A plan; nothing here is built.** It follows
[live-netcode-options.md](live-netcode-options.md) and was checked against the code at `7cb66cae` (SIM 35, PROTO 8).

## 1. Recommendation

**Build prediction of your own movement first, on today's protocol. Add tick stamps second, if the measured corrections
call for them.** This reverses the order in the options document, for three reasons:

1. **Stamps alone make play slightly slower.** The options document expected a 10–20 ms gain, when the client sent 60
   samples a second into a queue. The client now sends only changes and a 50 ms refresh, so the queue is nearly always
   empty and an input already plays in the first bundle after it arrives. A stamp has to add a safety margin: 5–10 ms
   in the model (§6).
2. **Prediction does not need stamps.** Within its limits the room keeps every action and button change, in order,
   and every client sees its own inputs in the log. It can already tell which of them have landed.
3. **What stamps add is accuracy.** Today a change lands one or two ticks from where a client would expect about 40 %
   of the time. That is 1–2 px of walking, or up to 4 px of climbing. With stamps it is exact unless the message is
   late. Whether anyone can see the difference is something the first release will measure.

The first release's prediction clock is also the clock that later produces the stamp, so none of it is thrown away.

## 2. Release 1: predict your own movement (no wire change, no `SIM_VERSION` change)

Each frame, the client takes its newest confirmed sim, replays its own unconfirmed controls through the movement step
alone, and draws its own Artificer there. Everything else is drawn from the confirmed sim, as now. The result is thrown
away and rebuilt each time, never hashed and never sent.

- **Sim call.** `Sim::predict_walk(&self, id, buttons: &[u8]) -> Option<PredictedWalk>` (position, velocity, facing,
  grounded, hovering, hover gauge). It shares code with `step_artificer` and the hover recharge, reads the confirmed
  cells and changes nothing. `step_artificer` takes `&mut self` today only to count hover ticks; that count moves to the
  caller. It returns `None` unless the Artificer is standing, and stops predicting while it is being reeled.
- **Clock.** The client keeps a *present tick* that advances with real time, about one echo delay ahead of the newest
  logged tick. It is measured as "where my changes land, minus where I expected them", and moves by at most 5 % of real
  time.
- **Which inputs are still pending.** The client keeps each button change and action it sent. When the log shows the
  next one in order, it is confirmed. Logged ticks the client holds but has not simulated are replayed exactly; pending
  changes follow at their expected ticks. A change that is late stays predicted, but the ticks the log
  shows without it are replayed without it: the body moves back by those ticks and keeps walking. The list is cleared on
  reconnect and seat change, and an entry expires after one second. A knockout keeps it, because the log keeps going.
  If the room's 15-tick hold runs out, the log shows neutral and prediction follows it.
- **Corrections.** The drawn position keeps the difference as an offset that fades over about 100 ms. Differences over
  64 px, respawns and teleports jump at once. The camera follows the drawn position.
- **Limit.** The body is drawn at most 6 px from the room's on each axis (`predict::LEAD_PX`), whatever its speed.
- **Aiming starts from the prediction** without that limit: a cast leaves from there, so the aim angle, the click's
  power and the Brush reach are measured from it and the shot passes through the cursor.
- **The aim guide starts from the prediction**, without the slide or the limit: its dots, "may hit you" warnings, Warp landing and
  Brush plan, and the caster's own body in its hit tests. `Sim::guide_warnings_from`, `warp_guide_from`,
  `stroke_warnings_from` and `plan_stroke_from` take that starting pose, read-only; without one they are the old guide.
  A stroke past the reach is clipped by the room, never refused.
- **The first dots of the guide are not exact.** In a long fall at 100 ms the shot starts up to 60 px below the drawn
  body. When the two are more than 6 px apart, the dots leave the body and ease onto the true path within its first
  quarter or six dots, whichever is shorter. The rest of the path, the landing mark and the warnings are true. The
  whole path is true if it bounces in that part, or if a wall lies between an eased point and its true one
  (`juice.rs` `ease_from_body`).
- **Never predicted:** damage, knockback, knockouts, respawns, statuses, Swift moves, spells and other players.

**Known cost: your body is drawn ahead of the shots coming at you**, by about 60 ms of movement at 40 ms RTT and
120 ms at 100 ms, plus the play-out buffer. At walking speed that is 4–10 px on an 8 px wide body, so a shot that
looks like a near miss can hit. A fast fall was 30 to 60 px ahead. The 6 px limit is the answer to that, and Instant
Movement off removes it. `netem_own_matrix` on the built version, rustc 1.97.1, three Tactical bots, eight 60 s matches at
each of 0, 1 and 2.5 % loss, all rows judged in the same matches:

| | Built (6 px) | No limit | 4 px | Off | No limit, Balls ahead too |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 100 ms: hits over 2 px clear of the drawn body | 51 of 201 | 67 | 43 | 0 | 43 |
| 100 ms: hits over 8 px clear, and the worst | 0, 8 px | 30, 32 px | 0, 6 px | 0, 2 px | 18, 32 px |
| 100 ms: random shots over 2 px clear | 6.5 % | 16.6 % | 2.3 % | 0 % | 2.7 % |
| 40 ms: hits over 2 px clear | 30 of 166 | 37 | 27 | 0 | 15 |
| 40 ms: hits over 8 px clear, and the worst | 0, 8 px | 12, 16 px | 0, 6 px | 0, 2 px | 5, 16 px |
| 40 ms: random shots over 2 px clear | 3.9 % | 7.2 % | 1.9 % | 0 % | 0.6 % |
| 100 ms, no loss, alone: pause after the first movement, p50 / p95 | 51 / 68 ms | 17 / 34 | 85 / 102 | 17 / 34 | 17 / 34 |
| Same: release → stands, p50 | 67 ms | 47 | 100 | 173 | 47 |
| Same: turn → moves back, p50 | 28 ms | 9 | 44 | 146 | 9 |

- **Counted:** direct hits and blasts by rivals. **Left out:** gas, liquid contact, lightning, and 8 hits with no path
  found. The hits themselves are the same with prediction on and off, checked in every run.
- **The limit costs** a pause of about three frames after each start at 100 ms. At 40 ms it adds none.
- **A soft limit was tried and dropped.** Three curves that ease towards 6 px also kept every hit within 8 px. The best
  (3 px, then half) paused 34 ms instead of 51 at 100 ms, but 34 instead of 17 at 40 ms, and at 100 ms it took 100 ms to
  stand still instead of 67 and 43 ms to turn instead of 28.
- **The guide keeps the full prediction** because a guide from the limited body would be wrong more often: over 8 px off
  in 32 % of about 715 sampled guides at 100 ms, against 17 % from the full prediction and 59 % from the room's body.

## 3. Release 2: tick-stamped inputs

### 3.1 Wire change

Both are appended, as the framing rule requires, and `PROTO_VERSION` becomes 9:

```rust
ClientMsg::LiveInputAt { seat: SeatId, tick: u32, frames: Frames }   // `frames` starts at `tick`
ServerMsg::LiveTiming { received: u16, late: u16, slack_min_ms: i16, slack_p50_ms: i16 }
```

`LiveInput` stays, and means "as soon as possible". Slack is how long before its bundle closed a stamped change
arrived; negative is late. `LiveTiming` goes twice a second, only to the connection it describes, only while it sends
stamps. It is never logged, broadcast or stored, so it needs no privacy decision.

`LogEntry` does not change. The room still writes the tick each input really played on.

### 3.2 What the room does

Each seat's queue becomes a short list of *changes*, each with a tick. Only a button change or an action takes a tick of
its own. A repeat of the current buttons only updates the aim and renews the hold. For each change:

`plays at = max(stamp, next open tick, previous change's tick + 1)`

| Case | Result |
| :--- | :--- |
| **On time** | Plays on its stamped tick |
| **Late** | Plays on the next open tick, in order. A late release or cast is never lost |
| **A burst after a stall** | Its changes play one per tick; its repeats collapse. No backlog forms, so today's two drain rules go away |
| **Early**, up to 12 ticks (200 ms) | Waits for its tick. An honest input arrives only a few ticks early, because the lead is mostly spent in flight |
| **Too far ahead** | The stamp is ignored: plays as soon as possible. This also covers a stamp left over from before an epoch restart |
| **Duplicate or earlier than the previous change** | Identical: collapses. Different: goes after the previous one. An accepted change can never be replaced |
| **Not your seat, malformed, or over 120 a second** | Refused, as today |
| **Nothing to play** | Holds the last buttons for 15 ticks from the last message that took effect, then neutral, as today |
| **List full** (30 changes) | Oldest change without an action goes first, as today |

The room closes each bundle on its own clock and never looks at whether a seat has sent anything.

**What a dishonest client can do.** It cannot act before its message arrives, change a closed tick, see anyone's waiting
inputs (they appear only in the closed bundle), or slow anyone else down. Stamping everything "now" gets it exactly
today's behaviour: it saves its own 5–10 ms margin and gives up accurate timing. Removing even that would mean delaying
everyone on purpose. I recommend accepting it.

### 3.3 How a client picks its lead

- **Start:** half the measured round trip plus 10 ms.
- **Margin:** 5 to 17 ms above the usual one-way delay, enough that fewer than 3 % of changes are late.
- **Do not chase TCP stalls.** One lost message costs 90–150 ms. A lead that hid it would add that delay to every input.
- **Raise** when two reports in a row are over the limit. **Lower** only after five seconds of spare slack.
- **Move** by running the present tick up to 5 % fast or slow: one tick takes a third of a second. If it is more than
  4 ticks out, such as after a network change, jump once.

**What a player feels.** With prediction, their own movement still answers at once; the drawn body moves up to 5 %
faster or slower for a moment, and a jump shows as one short slide. Other players see that person's actions later or
sooner by the same few milliseconds. **Without prediction, a player would only feel the added margin.**

## 4. What happens to everything else

| Area | Release 1 | Release 2 |
| :--- | :--- | :--- |
| **50 ms refresh** | Unchanged | Unchanged, and stamped. It is what keeps TCP stalls short |
| **15-tick hold** | Unchanged; prediction follows it | Unchanged |
| **Bots on a host's connection** | Not predicted | Keep sending `LiveInput`. Nobody feels their delay |
| **P2P guests** | Same as the relay | Same as the relay |
| **P2P host** | Almost nothing to predict | Lead is just the margin. The host still acts and sees sooner (§8) |
| **Reconnect** | Prediction off until "Syncing…" clears, then a fresh clock | Same; old stamps count as late |
| **Room handoff** | Unchanged | Waiting changes move with the room; ticks continue. A room cannot move between PROTO 8 and 9, as with any protocol change |
| **Open sessions** (shared Lab) | Not predicted at first | Keep sending `LiveInput` until they adopt prediction |
| **Replays, spectators, hash checks** | Unchanged | Unchanged: they read the log |

## 5. Commits

**Release 1**

1. **Measure the real client first.** `live-probe` gains `--sender client`: changes at once plus the 50 ms refresh. It
   sends 60 messages a second today, so the published loss table does not describe the shipped client. Record 40 and
   100 ms at 0, 1 and 2.5 % loss.
2. **`Sim::predict_walk`.** Test: for walking, slopes, hovering, liquid and landing on every built-in map, predicting N
   ticks equals running N ticks with nothing else going on. Golden replays and the native/WASI check stay identical.
3. **Present tick and pending list**, in the client's live driver, with nothing drawn. Tests: every change is confirmed
   once and in order through jitter, a lost message, a 300 ms stall, a hold that runs out, a reconnect and a knockout.
4. **Draw it:** body, camera, aim line, hover gauge, smoothing and the setting. Test: with the setting off, positions
   match today's. A check that prediction never changes a state hash. Correction counts go to the game bridge.
5. **Automated proof:** the network matrix reports felt delay and corrections, and a rendered relay walk checks them.

**Release 2, if §8 question 1 says so**

6. **Change list in the room**, still PROTO 8. Tests: the existing latency, rate, handoff and epoch tests, plus one
   that no change plays later than it does with today's queue.
7. **PROTO 9:** the two messages, placement by stamp, and slack reports. Tests: one per row of the §3.2 table; random
   stamps never panic, reorder, lose an action or grow the list; a silent or hostile seat does not change when bundles
   close or what other seats play.
8. **Client lead.** Tests: settles within two seconds after a delay change of ±60 ms, does not hunt under ±10 ms
   jitter, and stays under its cap at 2.5 % loss.
9. **Re-run commits 1 and 5's measurements** and compare.

**The smallest first release is commits 1–5.** Instant flash and sound for your own casts is a separate client-only
unit, and the natural next one.

## 6. Expected delay, and how each number is measured

*Confirmed delay* is from pressing to the room's log reaching you with that input in it. The play-out buffer (up to
about 3 ticks) and drawing come on top.

| RTT | Loss | Measured, p50 / p95 / p99 ms | Model, today | Model, stamped +10 ms | Changes off by ≥ 1 tick, today → stamped | Off by ≥ 3 ticks |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| 40 ms | 0 | 57 / 72 / 73 | 57 / 74 / 78 | 67 / 83 / 86 | 40 % → 0 | 0 → 0 |
| 40 ms | 1 % | 68 / 117–122 / 128–146 | 58 / 82 / 140 | 67 / 86 / 145 | 42 % → 2 % | 2.2 % → 1.0 % |
| 40 ms | 2.5 % | 91–94 / 137–141 / 183–190 | 60 / 125 / 157 | 69 / 128 / 157 | 44 % → 5 % | 5.6 % → 2.6 % |
| 100 ms | 0 | none | 117 / 134 / 138 | 127 / 142 / 146 | 40 % → 0 | 0 → 0 |
| 100 ms | 1 % | none | 119 / 201 / 262 | 128 / 191 / 266 | 43 % → 4 % | 4.3 % → 2.8 % |
| 100 ms | 2.5 % | none | 122 / 249 / 300 | 130 / 249 / 284 | 48 % → 9 % | 10.5 % → 7.0 % |

- **Measured** is kernel TCP from the options document §10, with the old 60-a-second probe. There are no 100 ms runs.
- **Model** is `node scripts/live-input-model.mjs`: about 7 seconds on one core. It matches the measurement with no loss
  and is too optimistic with loss, because it leaves out TCP's congestion window and lost acknowledgements. Use it to
  compare columns, not as a forecast. A 5 ms margin costs 4–5 ms instead of 8–10.
- **Your own movement**, with release 1, should respond within one frame in every row, instead of after the confirmed
  delay plus the buffer. That is the change a player will notice.

| Number | How it is measured, with no person involved |
| :--- | :--- |
| Confirmed delay, bundle gaps | `scripts/netem-live.sh` with `--sender client`, all six rows, before and after each release |
| Felt delay | Network matrix: press → first frame whose drawn position moves. Target: one frame, p95 |
| Corrections | Matrix and rendered walk: count, size and cause (own timing, or something that hit the player). Target: at most one over 4 px per 10 s from own timing at 40 ms and 1 % loss |
| Near misses that hit | Matrix with bots: hits where the drawn body was clear of the shot, prediction on and off |
| Late changes, slack, lead over time | Matrix, from `LiveTiming` (release 2) |
| Cost of prediction | Time for 12 ticks of `predict_walk` in `ca_bench`, native and wasm. Target: under 0.1 ms a frame |

The netem rows need the `sch_netem` module loaded on the host. The matrix does not.

## 7. Where the options document is out of date

- **§1, "Where the time goes":** written for PROTO 6. The relay sets `TCP_NODELAY`, both standing backlogs drain, and the
  client no longer sends every tick. The 150–600 ms figure and its "stays there" no longer apply.
- **§4.1:** says every prediction needs a stamp or an acknowledgement. The log already works as one for ordered changes.
- **§5, P3:** the 10–20 ms gain is now a 5–10 ms cost. P0 and P1 are done, and P2a's buffer now drains.
- **§7:** a ping round trip and an input echo delay already exist in the client.
- **§8:** lists P3 for a protocol bump, correctly, but PROTO 7 and 8 have been used since. This would be 9.
- **§10:** the loss table used a 60-a-second sender, which the shipped client is not. Its T1′ trigger also relies on
  relay metrics that are on hold for privacy; `LiveTiming` does not replace them.

Still right: the room never waits, aim matters only when acting, rollback is too costly, and stamps help an unreliable
channel later, because order would no longer depend on arrival.

## 8. Questions, with recommended answers

1. **When should release 2 be built?** If release 1 misses the correction target in §6, or before moving inputs to an
   unreliable channel. Otherwise leave it.
2. **Is a 5–10 ms later cast acceptable in return for exact timing?** Yes, but only once prediction hides it for the
   player's own movement.
3. **Should the P2P host's own inputs be delayed to match its guests?** Not yet. Stamps make it a small change to the
   host's lead. Measure the difference between the seats first.
4. **Should bundles go out 60 times a second instead of 30?** Not in either release. It would save about 8 ms, roughly
   the margin, for twice the messages. Measure it after release 1.
5. **Relay UDP or WebTransport?** Still deferred: it costs money and is the operator's decision. No lead can hide a
   TCP stall, so this remains the only real fix for lossy links.
6. **P2P data channels:** nobody has measured how they recover from loss. Do that before relying on any number here for
   P2P.
