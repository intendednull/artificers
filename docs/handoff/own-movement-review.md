# Review: your own movement is drawn at once

Branch `feat/tick-stamped-inputs`, release 1 of [tick-stamped-inputs.md](tick-stamped-inputs.md). Client only: no
`SIM_VERSION` or `PROTO_VERSION` change. Measured with rustc 1.97.1 on SIM 36.

## Outcome

- **Your Artificer moves in the frame after a press**, at any round trip: 9 ms median, against 83 ms at a 40 ms round
  trip and 146 ms at 100 ms before.
- **It is drawn at most 6 px ahead of the room's body.** No hit landed over 8 px clear of the body on screen.
- **A smaller mismatch remains.** At 100 ms a quarter of the hits (51 of 201) still land 2 to 8 px clear of the drawn
  body. With the setting off, none do.
- **Prediction changes only what is drawn.** The same matches with it on and off gave the same hits, for the same damage
  on the same ticks. Nobody is hit more often than today.
- **Instant Movement** in Settings → Video turns it off. It is on by default.

## What changed

| Part | Where |
| :--- | :--- |
| Predicting the walk from the confirmed sim, read-only | `Sim::predict_walk` |
| Which of your inputs are still on their way, and when they will land | `play/predict.rs` `OwnInput` |
| Where the body is drawn: corrections slide away in about 100 ms, then the 6 px limit | `play/predict.rs` `OwnBody` |
| Aim angle, click power, Brush reach and the guide start from the full prediction | `Actors::launch`, `Net::own_pose` |
| The guide's first dots join it to the drawn body | `juice.rs` `ease_from_body` |

## Near misses that hit

What was wrong first: the body was drawn the whole way ahead, so a hit could land up to 32 px clear of it. A walk leads by
8 px at 100 ms and a long fall by over 60. What changed: the limit.

`netem_own_matrix`: the real client and room on an emulated network, three Tactical bots, eight 60 s matches at each of
0, 1 and 2.5 % loss. All columns are judged in the same matches; only the first is built.

| | Built (6 px) | No limit | 4 px | Off | No limit, Balls drawn ahead too |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 100 ms: hits over 2 px clear | 51 of 201 | 67 | 43 | 0 | 43 |
| 100 ms: hits over 8 px clear | 0 | 30 | 0 | 0 | 18 |
| 100 ms: worst | 8 px | 32 px | 6 px | 2 px | 32 px |
| 100 ms: random shots over 2 px clear | 6.5 % | 16.6 % | 2.3 % | 0 % | 2.7 % |
| 100 ms: random shots through the drawn body that do nothing | 6.4 % | 16.3 % | 2.3 % | 0 % | 2.7 % |
| 40 ms: hits over 2 px clear | 30 of 166 | 37 | 27 | 0 | 15 |
| 40 ms: hits over 8 px clear | 0 | 12 | 0 | 0 | 5 |
| 40 ms: worst | 8 px | 16 px | 6 px | 2 px | 16 px |
| 40 ms: random shots over 2 px clear | 3.9 % | 7.2 % | 1.9 % | 0 % | 0.6 % |

- **Counted:** direct hits and blasts by rivals, 367 in all.
- **Left out:** gas, liquid contact and lightning, and 8 hits with no path found.
- **How sure:** the hit counts are small. The limit clearly removes the long misses. 51 against 43 says little.
- **Not separated:** real Balls that cross the drawn body and do nothing. About half of them do nothing with prediction
  off too, so only the random shots are used for the reverse case.
- **Machine speed cannot change the numbers.** The first run of each of the 12 rows is made twice and was equal in every
  number.

## Hard limit against a soft one

Medians, alone, no loss. The soft curve is the best of three tried: exact for 3 px, then at half speed up to 6.

| | Hard, 100 ms | Soft, 100 ms | Hard, 40 ms | Soft, 40 ms |
| :--- | :--- | :--- | :--- | :--- |
| Pause after starting to walk | 51 ms | 34 ms | 17 ms | 34 ms |
| Release → standing still | 67 ms | 100 ms | 47 ms | 47 ms |
| Turn → moving back | 28 ms | 43 ms | 9 ms | 18 ms |
| Hits over 8 px clear | 0 | 0 | 0 | 0 |

The rule was to take the soft one only if it clearly shortened the pause without making stopping slippery. It saves one
frame at 100 ms, adds one at 40 ms, and stops and turns more slowly. The hard limit is built.

## Aiming

- About 715 sampled guides a row (the starter book's flying spells, all the way round) against the guide from where the
  room later has the body. Over 8 px off at 40 ms: 16 % from the full prediction, 19 % from a body limited to 6 px, 45 %
  from the room's body. At 100 ms: 17 %, 32 % and 59 %. The median from the full prediction is 1 px.
- 27 of 28 real casts that ended on terrain landed 1 px from the guide shown at the click. The other was 87 px off: a
  player falling fast moved 5 px between that frame and the cast, which put the shot on the other side of a ledge.
- A shot that bounces back at its walking caster lands where they are by then. No guide knows that.
- In a long fall at 100 ms the shot starts up to 60 px below the drawn body. The guide's first dots are bent to join
  them and are not exact; the landing and the warnings are.

## Slow answers to a press

Among bots at 100 ms, 25 of 394 presses were answered after the first frame. In 15 the press included a hover and the
predicted body had not crossed a pixel sideways yet. In 10 the change was planned but the predicted body did not move;
the measurement does not say what held it. None was for want of a prediction. Not worth fixing now.

## A page that runs many ticks in one frame

The final-tide alert was lost because it hung on an event of one tick. Own-body placement reads no events and no
`record()`: it looks at the sim after the batch. One case was wrong. After a stall of about two seconds a frame runs up
to 128 ticks, enough for a knockout and an immediate respawn. No frame then saw the body down, so the new life slid in
from the old one's place, by at most 6 px for about 100 ms. The lives left now tell the two apart.
`a_blink_a_blast_or_a_new_life_inside_one_frames_ticks_leaves_the_body_in_place` runs a blink, a blast and a knockout
inside batches of 13, 30, 60 and 128 ticks. It failed before the fix, on the new life at 128.

**Long frames set the prediction back.** Found by the first rendered walk. The page hands the match at most 100 ms a
frame, and the prediction's clock counted those steps while the room runs in real time. After one 400 ms frame the body
was predicted 0 to 3 ticks ahead instead of 8 for more than two seconds, until enough new presses had landed. A page
that always takes over 100 ms a frame never recovered. The clock is now the session's own, real time for online rooms.
`live_trial_long_frames_do_not_set_prediction_back` caps its frames as the page does and failed before the fix.

**The first guess of the clock.** After a reconnect it came from the oldest page of the log, so prediction waited for
three new presses. It now follows the log. The lead's review found that a slow first round trip then stayed in the
guess (24 ticks ahead for good); the newest tick and the trip are now kept apart.

## Checks

| Check | Result |
| :--- | :--- |
| Client tests, clippy on sim, content and client | 420 passed, 10 skipped (run by hand), on `b8130665`; clean |
| `predict_walk`: lands where the real tick lands | All windows on 14 of 15 maps; 88 of 90 on `alchemists_cistern`, where the other two contain a knockout |
| Goldens and native against WASI | Pass, 7 of 7 the same, on `24d143df`. No sim, content or harness library code changed since |
| Cost of a frame of prediction, 12 ticks on the large flood map | Median 0.017 ms native, 0.032 ms wasm; worst 0.085 ms; the target was under 0.1 ms |
| Near-miss matrix, even frames (48 bot runs of 60 s) | 40 ms: 30 of 166 hits over 2 px clear of the drawn body, 0 over 8. 100 ms: 51 of 201, 0 over 8, worst 8 |
| The same with a 150 ms frame every second, every tenth 400 ms | 40 ms: 37 of 154 over 2 px, 0 over 8, worst 7. 100 ms: 31 of 146 over 2 px, 1 over 8 (9 px). With prediction off the worst was 5 px there, against 2 with even frames |
| Press to the drawn body, 100 ms, middle and 95th percentile | Even frames 9 and 16 ms (room's body 151 and 284); uneven 11 and 235 ms (168 and 377), as a press can fall inside a long frame |
| Full CI | Pass on `368cbb6d`, this branch with v0.36.0 merged. `sim_id` is unchanged. Only client code, tests, walk scripts and docs changed after it |
| Rendered walk | Pass on `b8130665`, about 7 frames a second in software: 267 frames, never over 6 px; a press moves the drawn body after 13 ms and the room's after 287 ms (medians of 8) |
| Page hidden for 30 s, real relay | Pass on `b8130665`: socket closed after 9.6 s, rejoined 1.2 s after the return, in step after 2.4 s, nothing drawn from a stale prediction, same live hash |

## Known limits

- Damage, knockback, spells, statuses, Swift moves and other players are never predicted.
- The Carry line and sticky spells attached to you still follow the room's body, so they trail by up to 6 px.
- Shared Lab sessions are not predicted.

## Rendered walk

`scripts/ui-walk.mjs --e2e --own-body --shots DIR` (`own-body-walk.mjs`, `delay-proxy.mjs`): two muted pages, a host and a guest, in
a Live Trial on a relay on this machine. No bot, so that nothing else moves the guest.

- **Delay.** A small Node TCP proxy in front of the relay holds every chunk for 50 ms each way, in order, for both
  pages. No kernel module or root is needed. The walk first checks that a press takes over 100 ms to move the room's body.
- **Every rendered frame** the page records the tick, `predict.room`, `predict.drawn` and `predict.launch` from the game
  bridge, as `blank-frames.mjs` does. The first two must never be more than 6 px apart on an axis.

| Step, by real keys and mouse | Must hold | Picture |
| :--- | :--- | :--- |
| Hold right, release, hold left, turn | The drawn body moves within 50 ms of a press (median; or the next frame on a slow renderer), and always before the room's | Walking with the guide up |
| Hover up for two seconds, let go, hold the mouse on a far point while falling | `launch` gets over 25 px below `drawn`; the guide's landing mark does not depend on the drawn body | The frame with the widest gap. The guide was a single dot in the one looked at, so the easing rests on its headless tests and the approved stills |
| The guest blasts its own feet while standing still, which is not predicted either | The room's body is thrown at least 8 px; the drawn one stays within 6 px and settles on it | A frame of the blast |
| The guest knocks itself out and clicks a new place | `drawn` is null while down; the first frame of the new life is within 6 px of the new place | The first frame of the new life |
| Hold the guest's page for two seconds while it walks | It catches up; still within 6 px | None |
| Turn Instant Movement off and walk | `drawn` and the room's body are the same once the slide is over | None |

- **At the end** both pages agree on the live hash, no change was lost, and the console is clean.
- **Without a browser:** `node --test scripts/test-own-body.mjs` checks the judging functions and the proxy.
- **Pictures** are taken from the canvas inside the frame that meets the condition, since a screenshot comes frames later.
- **Load.** Two pages with Mesa on pinned cores, muted, started under load 9, not at the same time as another walk.
