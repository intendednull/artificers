# Live Trial: playable real-time matches (Live-3, Live-4 and Lives in Live)

Author: Claude Opus 5.5 (Live Trial builder), 2026-12-20. Branch `feat/live-trial`, on main bfff1dca.
`SIM_VERSION` 29 → 30: Live Trial lives and the Sticky detach on respawn. `PROTO_VERSION` stays 6: no wire
change. Turn-Based and open Sandbox are bit-identical: the three golden replays re-record with every
checkpoint unchanged.
Contract: [live-and-wego-spec.md §2](live-and-wego-spec.md), [lives-spec.md §2](lives-spec.md).
Built on Live-1 ([live1-lab1.md](live1-lab1.md)) and Live-2 ([live2-lab2.md](live2-lab2.md)).

The operator asked on 2026-12-20 for "a game mode where there are no turns, and everyone plays in real
time, and the turn cooldowns are just seconds." This unit makes Live Trial playable from the lobby to the
post-match screen.

## What a player sees

- **Lobby.** `select.lobby.play_style` offers Turn-Based or Live Trial. Live Trial hides the turn, retreat
  and Sudden Death round rows, because they mean nothing in real time. It keeps the Sudden Death switch,
  which starts at 90 / 120 / 150 s on S / M / L maps. In Live Trial, Add Bot cycles Easy and Tactical: there
  is no hot seat, and LLM seats are refused (spec §2.4).
- **Match.** Everyone moves, aims and casts at once.
  - A click casts at once. Power follows the cursor's distance from the Artificer: 20 % at the feet,
    100 % at 180 px (spec §2.2).
  - The touch slingshot works unchanged, with power from the pull.
  - The dock shows each spell's remaining cooldown in whole seconds ("4s"). A spell is dimmed during the
    0.6 s global recovery.
  - The turn banner reads Live Trial, Shielded, Knocked out, Choose respawn · Ns, Dropping you in · Ns · move to
    choose ("tap to choose" on a phone), or Eliminated · Watching.
  - The timer shows time to Sudden Death, then SD, then LAVA. At the ceiling, the arena
    glows and a brief “Final tide — everyone burns!” warning appears. Damage numbers
    show the heat pulses. Reduced Flash keeps the heat pattern still. The respawn prompt
    takes priority over the Final tide label. Clocks hide during sync.
  - The round counter shows your lives, and `hud.artificer.<idx>.lives` shows pips for every Artificer.
- **Lives (sim).** Each Artificer has 4 lives. A knockout with a life left puts it down for a 2 s
  knockout beat (120 ticks). Then its player has 8 s (480 ticks) to click or tap anywhere on the map
  to drop in there (`Act::Respawn`, SIM 32 / PROTO 7). The sim snaps the pick to the nearest valid
  spot within 16 px. A ghost shows that spot under the cursor: cyan when it's valid, red when nothing
  near is valid. If the player doesn't pick, the fallback places it at the open spot farthest from
  enemies. Whoever does nothing at all is dropped in there by their own page 5 s after the knockout
  (see [below](#dropped-in-after-five-idle-seconds)). Either way it gets full HP and hover, plus a 2 s shield that blocks ordinary damage and ends on any
  cast. A down Artificer is still in play for the win check, and the last team standing wins. Bots
  drop in as soon as the window opens: Easy at a seeded random candidate, Tactical at a candidate
  with a sightline to an enemy, about 160 px away.

## Design decisions and departures

| Item | Decision | Status |
| :--- | :--- | :--- |
| Respawn placement | Pick-anywhere with `Act::Respawn { x, y }` for 8 s after the 2 s knockout beat, then the fallback (SIM 32, PROTO 7) | Operator approved 2026-12-20; built |
| Picker UX | One click or tap drops in at once, with no separate "Drop Here" confirm. While the window is open the camera fits the whole arena, at less than one pixel per cell when a Large map needs it on a phone. Dropping in returns it to the Artificer at the player's own zoom | Advisor review 2026-12-20 |
| Phone tap | While the player is down, the HUD still projects the local seat as active, so a finger on the arena starts a slingshot. A still slingshot release (inside the deadzone) is the map tap. It casts nothing, and the picker ignores it outside the window | Found by the phone walk |
| Simultaneous picks | Placed in the tick's rotating seat order. Each pick is snapped against the Artificers already placed, so two clicks on one spot never overlap | Built |
| Cooldowns through a knockout | Keep counting; dying never recharges a spell | Operator confirmed 2026-12-20 |
| Lives count | Fixed at `LIVE_TRIAL_LIVES = 4` in `LiveState`; no `MatchConfig.lives` | Operator confirmed 2026-12-20: no lobby control for now |
| Cooldown seconds | The shared points→seconds curve (`sim::cooldown`, SIM 31) | Built |
| Spawn shield | HP and stains are restored after the tick, and that tick's `Damage` events for the shielded Artificer are dropped. Knockback still applies, leaving the grid still rings out and final heat lands after shield restoration | |
| P2P host input delay (spec §2.1) | Not built: a P2P host's own inputs reach its sequencer without delay | Backlog |
| LLM seats | Refused in Live rooms, as the spec says | |

## Architecture

- `crates/sim/src/sim/lives.rs`: lives, down timer, placement and shield.
  - The state lives in `LiveActor` (`lives`, `down`), so Turn-Based and open Sandbox hashes are unchanged.
  - `Sim::live_life(id)` and `Sim::live_sudden_death_in()` serve the HUD and bots.
  - `restore` validates the new fields.
- `crates/client/src/play/live.rs`: the live client driver. It reuses the room session `Net` already owns,
  and the room's `RoomCore` already starts Live rooms (Live-2).
  - Per frame it samples the local human seat and the bot seats it owns at 60 Hz as `LiveInput`, and runs
    only logged bundles through the adaptive jitter buffer (`recommended_live_step(3)`).
  - It catches up in 12 ms slices past a 12-tick backlog.
  - "Catching up" means more than 10 s behind (spec §2.1). A jitter buffer always holds a few ticks.
  - The HUD projects the local seat as the active one (`workshop::local_turn`), as the Lab does.
- `crates/agent/src/live.rs`: `LiveBot`, the reactive bot (spec §2.4).
  - Each decision runs at most 48 `Sim::preview_shot` calls on the world as it is, with no sim clone:
    heaviest ready spell first, six elevations and four powers.
  - Easy decides 3 times a second and takes only clean shots. Tactical decides 6 times a second and also
    takes near misses within 3× tolerance.
  - It holds mid range and backs away from hot ground. Out of position, it closes in, and turns round for a while only when that
    gets it nowhere.
  - `crates/agent/src/stride.rs` moves its feet: on foot where there is ground, a hop, and hover only for a gap or a wall it has the
    fuel for. Each way is tried out with `Sim::predict_walk` or a small flight model first, so no bot sets out over a pit it cannot
    cross. It looks where it goes three ticks after it aims, so the two never add up in one tick.
  - `crates/agent/src/attention.rs`: nobody shoots in the first four seconds. Whoever hasn't cast for eight seconds draws the nearest bot,
    whoever else is nearer to it, and five seconds later a second one. No third one sets out. Hits they take don't count: strays and burning
    ground find everyone. A Tactical Bot drops in within sight of such a player if nobody is with them.
  - Out of everyone's sight for a second or so, `crates/agent/src/way.rs` looks for a way to a place with a shot: nearest first, over
    8 px cells, at most 120 a tick. It counts the fuel between two footings and digs where rock is in the way. A bot that gets
    stuck remembers where.
  - It climbs out of the Lava Tide's way, drops in above it, and prefers the rival with the most lives left.
  - Easy aims at where its target is and shoots up to 20 degrees off at one who walks.
- `crates/harness/src/live.rs` and `artificers-cli live`: headless Live Trials of reactive bots, with
  invariants checked every tick and a hash trail every 120 ticks.

## Verification

Toolchain `rustc 1.97.1 (8bab26f4f 2026-07-14)` from the flake. Each worktree has its own `CARGO_TARGET_DIR`.

**Headless suites** (`nix develop .#headless`), on main 02701c72 (SIM 28):

- `cargo nextest run -p sim -p content -p agent -p ui -p proto -p harness -E 'not test(lab1_restore_mutation_fuzzer_50000)'`:
  814 run, 811 passed. Three failed, all from this branch, and all were fixed and re-run green:
  - The new lives id was not yet covered by a headless suite.
  - An e2e assertion counted events that `deliver_all` had already consumed.
- `cargo nextest run -p ui --test walk -p harness --test live2_lab2_real_sim_e2e`: 7 passed. These include
  `real_sim_live_trial_reactive_bots_play_a_whole_match_over_the_sequencer`: three peers, each with a
  reactive bot sending `LiveInput` through `RoomCore`, play to one survivor with identical 120-tick hash
  trails and no desync.
- The 50,000-iteration restore mutation fuzzer passed with the new `LiveActor` fields:
  `2058 s, 0 panics`, before the rebase onto SIM 28.
- `live1_immediate_death_and_win_check` now asserts the Lives rule: a ring-out costs one of four lives,
  the Artificer is placed back after 120 ticks with a shield, and the match goes on.

**Headless Live Trials** (`artificers-cli live`, reactive bots, invariants every tick):

| Map | Seats | Outcome | Length | Knockouts / respawns |
| :--- | :---: | :--- | ---: | :--- |
| drowned_apothecary, seeds 1–4 | 2 | a winner every time | 58–122 s | 4–7 / 3–5 |
| gallows_bridges, powder_mill, volcanic_forge, obsidian_spire, belltower_foundry | 4 | a winner every time | 46–148 s | 14–15 / 11–12 |
| crystal_conduit, skyforge_aqueducts | 6 | a winner every time | 46–169 s | 21–23 / 16–18 |

Cost: a 6-seat Tactical match under continuous combat takes 20.6 s of wall time for 10,140 ticks
in a native release build. That is about 2.0 ms per tick for the sim plus six bots; idle seats cost
0.02 ms per tick. The Live Trial builder owns Android emulation. The client lead owns device timing.

Matches run shorter than the spec's 2.5–4.5 minutes because bots trade blasts constantly. Under rule 12
this is reported, not tuned.

**Rebased onto SIM 29** (`feat/spellcraft-library` 7638ff4e, throwaway branch `test/live-on-29`): one export
conflict, resolved. `detach_lost_hosts()` now runs before a down Artificer is placed again. The Lives,
`live1_lab1` and Live e2e tests pass (23 of 23). 4-seat Live Trials on three maps end with winners.

**Rendered browser playtest** (`scripts/ui-walk.mjs`, headless Chromium with `--mute-audio`, 1280×720,
`tests/ui/real/suite_f_live_trial.json` on the real services):
- The player picks Live Trial in the lobby, adds two bots and starts a four-seat match.
- The HUD reads Live Trial, 4 lives and the Sudden Death clock.
- A real click casts at once, and the dock counts seconds.
- The match plays to the post-match screen. 41 steps pass, with 0 console errors and 0 layout findings.

The first browser runs found three bugs that native tests could not see. Each is fixed and now has a
test:
1. `std::time::Instant` panicked on wasm in the live driver.
2. The post-match card and cast log were blind to Live ticks: `RoomSim::tick_multi` bypassed the
   scorecard.
3. Lives pips were missing from the Artificer cards.
`live_trial_bots_move_cast_score_and_both_peers_agree` (native client, two relay peers, two host bots)
now guards the driver, the bots, the scorecard and hash agreement.

**Spawn shield against instant deliveries** (found by Astra's review of 7cced819). A Line resolves its
hit inside the caster's input, before the shield used to take its baseline. The shield is now captured
before any input, and only a cast by the shielded Artificer itself releases it for that tick.
`crates/content/tests/live_trial_shield.rs` fires a real Line from either seat with the timeline
shifted by 60 ticks, so both input orders run:
- shield ticks 30 and 120 (the last protective tick): no HP lost, no Damage event;
- tick 121: the same Line lands;
- the victim casting on the same tick: the Line lands.
With the old ordering the test fails ("no HP lost", left 12, right 0).

**Slow frames.** The first rendered P2P walk ran two pages under software rendering at a few frames a
second, and the host fell more than 10 s behind its own sequencer ("Syncing..."). Each frame now runs at
least the ticks its time produced, and catch-up gets three quarters of the frame (12–120 ms).
`live_trial_slow_frames_keep_pace_with_the_sequencer` checks 4 frames a second natively.

**Final gate** on the branch rebased onto bfff1dca:
- `scripts/ci.sh` on 4155940b:
  - fmt, deps, licenses, wasm-bindgen, browser storage, and clippy for the workspace and wasm32 net:
    all green.
  - Headless tests: 1025 passed, including the 50,000-iteration restore fuzzer. Doc tests: 58 passed.
    net wss: 3 passed.
  - The run stopped at the native client stage on one timing-sensitive assertion in my new test,
    fixed in c59c5c03.
- Re-run on the rebased tree (`view.rs`, scripts and ledgers differ from 4155940b): fmt; workspace
  clippy; `cargo nextest run -p client` (329 passed); `-p ui --test walk` (4 passed); `trunk build`;
  `scripts/p2p-proof.sh` (all green: same hash trail, same outcome, HostLeft, no console errors).
- Browser walks, muted headless Chromium pinned to four cores, on the rebuilt `dist/`:
  - `tests/ui/real/suite_f_live_trial.json` at 1280×720: four seats to post-match, 41 steps, 0 layout
    findings, 0 console errors. Pips show on every card, and the post-match card records dealt,
    environment damage, KOs and the cast log.
  - `ui-walk --p2p --live`: a WebRTC Live Trial of 11,520 ticks, with the same outcome and identical live
    hashes at all 96 checkpoints on both pages; HostLeft and clipboard parts pass; 0 console errors.
  - `ui-walk --e2e --live`: two pages over two local relays and the dev proxy. The guest's socket is
    dropped at tick 609 and it reconnects in 1.2 s. The match runs 11,056 ticks with identical live
    hashes at all 93 checkpoints, and both pages clear the seat token; 0 console errors.

## Full tide regression (SIM 35)

On the last rise the whole arena remains lethal, even if every lava cell drains. Every 30
simulation ticks the heat takes one eighth of maximum HP, rounded up, from each standing
player. It reaches through shelter, wet status, Cleanse and spawn shields. This burn earns
no player damage or knockout credit. Movement, casts, life counts and respawn windows
continue. A team with a pending respawn is still in play. Resolve all simultaneous losses
before declaring the last team standing. No surviving teams means a draw.

Eight pulses consume one full life in at most 240 ticks. In Live Trial, four lives and
three maximum 600-tick placements take at most 2,760 ticks (46 s) after the last rise.
Turn-Based has one life. At most 240 further simulation ticks of contested play remain,
plus the normal phase resolution. That permits at most two more turn starts at default
60-tick intro and 60-tick resolve, or 120 at the one-tick minima. Unlimited action time
cannot suspend damage. Rise cadence, ordinary lava contact and Sudden Death off are
unchanged. Practice and the Lab have no final heat.

The original four-seat Gallows Bridges idle run was still active at tick 27,000 (450 s).
On rustc 1.97.1, the SIM 35 content test reached full height on tick 11,731 and a draw on
12,511, with matching events after restore. Run
`cargo test -p content --test live_full_tide --test enhancement_extremes` and
`cargo test -p sim --lib final_tide`. The stress test leaves the arena dry at each rise
so a cloud, maximum-strength well or Sticky charge can persist inside the danger zone.
The Gallows test uses real terrain and lava. The command
`artificers-cli live --map gallows_bridges --seed 17 --seats pass,pass,pass,pass --max-ticks 27000`
reproduces the idle match. The CI script compares native and WASI reports. The local
browser check is `node scripts/ui-walk.mjs --e2e --final-tide --size 1280x720`.

## Dropped in after five idle seconds

A knocked-out player can't be hurt for up to 10 s, so somebody who did nothing at all got a long rest with every
life, and in some line-ups won more than an even share. Now the page of a player who does nothing for 5 s after the knockout
sends an ordinary `Act::Respawn` at `Sim::respawn_fallback`, the place the room would choose. The rules, the
protocol and `sim_id` stay the same, and the room still places everybody after 10 s.

- **What counts as doing something:** a key pressed or held, a mouse button, the wheel, a pointer that moved, or a
  finger. Once is enough: that player keeps the whole 10 s of this knockout. A key held since before the knockout counts too.
- **What the player reads:** "Dropping you in · 3s · move to choose", counting down from the moment a place can be picked. As soon as they do
  anything it is "Choose respawn · Ns".
- **What the player sees:** on the desktop the cyan marker stands where the page will put them, and follows the mouse again once it moves.
- **A refused place** (somebody just walked there) is tried again every half second, without "Not safe there".
- **Hidden pages** aren't drawn, so they leave it to the room. Coming back to the page counts as doing something.
- Each page only drops in its own player. Bots, Turn-Based matches and spectators are untouched.

Measured on SIM 43 with bots, 240 matches per line-up (±6 points). Wins of a player who never does anything, in percent:

| Against | Even share | Dropped in after 10 s | After 5 s |
| :--- | ---: | ---: | ---: |
| 2 Easy | 33 | 57 | 36 |
| 2 Tactical | 33 | 45 | 36 |
| 1 Easy, 1 Tactical | 33 | 44 | 33 |
| 3 Easy, 2 Tactical | 17 | 62 | 43 |
| 5 Tactical | 17 | 67 | 54 |

With five opponents standing still therefore still pays, only less. 3 s brought it down a little further (38 and 47) and
leaves hardly any time to look around. In those runs the rules themselves placed the idle player after 5 s.

## Pick-anywhere respawn (SIM 32, PROTO 7)

Verification on the branch rebased onto e55c25fc, rustc 1.97.1:
- `cargo nextest run -p sim -p content -p agent -p ui -p proto -p harness` (excluding the 50k fuzzer): 886 passed.
  `cargo nextest run -p client`: 346 passed. fmt, workspace clippy and wasm32 client clippy clean.
- New tests:
  - sim `lives`: the window, the last-tick pick, simultaneous picks in seat order, restore mid-window and Turn-Based refusal;
  - content `live_trial_shield`: a picked spot gets the shield in both seat orders;
  - harness `live_respawn_pick`: bots pick every respawn, an idle seat falls back at exactly 600 ticks;
  - proto: a PROTO 6 Hello and a PROTO 6 room handoff are refused;
  - client `live_trial_human_pick_drops_in_over_the_relay`.
- Golden replays: only `sim_version` changed; every Turn-Based checkpoint is identical.
- Release web build: 5,579,013 B after Brotli, 20,987 B under the 5,600,000 B budget.
- Browser walks (headless Chromium, `--mute-audio`, Mesa llvmpipe under Xvfb):
  - `ui-walk --live-pick` (desktop) and `--live-pick --mobile` (800×360). Sunken Orchard (L), zoomed in so the arena
    does not fit, knocked out, the view fits the arena (1.246 and 0.623 px per cell), one click or tap on the far
    side drops in there with the shield up and no cast, then the camera returns to the player's zoom.
  - Real suites H (desktop) and I (phone): no pick during the knockout beat, the 8 s window on the banner, the
    fallback with the shield.
  - `ui-walk --e2e --live` (two pages, two local relays and the dev proxy): the guest knocks itself out, its socket
    is closed during the knockout beat (tick 1010), it reconnects in 1.1 s, and its next pick (clicked at tick 1100)
    appears to drop it 38 ticks later. This SIM 32 walk checked the banner only. It could also
    count a later knockout’s pick and cannot establish a same-life recovery. The final live hash
    agreed at tick 6960 (58 checkpoints). See the SIM 33 placement checks below.
  - `ui-walk --p2p --live`, run twice: host and guest each knock themselves out and pick; six picks a run, 44–62
    ticks after the click, none by fallback; identical outcome and live hashes (56 and 48 checkpoints); HostLeft
    and clipboard parts pass; 0 console errors.

### SIM 33 placement checks

On touch, the dock, move pad, aim row and joystick ring now clear the map during a knockout.
The cards dim to 35% opacity. A tap passes through the cards and Feedback to the picker.
The banner and Pause stay available. `ui-walk --live-pick --mobile` checks the formerly covered spots.

The relay walk records the guest’s tick, remaining countdown and number of clicks sent in the same
browser task that closes its WebSocket. It now requires an actual `Respawned` event caused by a new
click before or on the deadline. The last event survives rapid catch-up between frames. The driver
waits for the whole arena to fit and avoids screen controls. The newest check also compares the
single guest seat and remaining lives with the values at the socket drop.

Three separate `ui-walk --e2e --live` matches with a socket drop on the default map passed on
the SIM 33 development web build. Each had five confirmed clicks and no automatic placements
after a click. All ended with the same outcome and final live hash on both peers and zero console
errors. The third run also asserted seat 1 and three lives.

| Drop tick | Click tick | Placement tick | Deadline | Final tick | Checkpoints |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 982 | 1,088 | 1,129 | 1,560 | 7,172 | 60 |
| 970 | 1,090 | 1,127 | 1,560 | 6,741 | 57 |
| 990 | 1,086 | 1,127 | 1,560 | 7,800 | 65 |

A two-page WebRTC check of the optimized client also reached a common outcome and final
hash at tick 7,924, with 67 checkpoints apiece. Both players placed by click. The remaining
parts of `--p2p --live` checked the host closing its page and clipboard access being denied.
There were no console errors.

A [longer outage on Sunken Orchard](../playtest/enhancement-flood.md) exercises missed inputs,
render delays and the deadline together. The simulation keeps counting while the player is offline.
When a browser reports that the network is back, a visible tab retries immediately. The ordinary
backoff still handles dropped connections with no browser event.

### Reading the clock and cast log

Real four-player matches can finish before the 90-second check on Gallows Bridges.
The desktop and phone walks require either a visible SD timer during play or a result
confirmed by the local sequencer by tick 5,580. Both scripted Suite L walks keep six
players alive through SD so that clock placement is always checked.

The scorecard uses the simulation tick of every cast. Several bots can cast in the
first second. The desktop walk on the SIM 34 candidate checked 142 casts through 1:18.
Both real Live walks check all lines for a time, caster and spell, monotonic order and
progress beyond 0:00.

### Sending controls and the per-seat input budget

A connection can drive one human and five bots. Sending one message for each seat at
60 Hz competed with casts, pings and picks. Live Trial now sends the latest sample on
a button change or action. Every action carries its aim. The player's own seat also sends
its latest buttons and aim every 50 ms, changed or not (see
[Held controls under packet loss](#held-controls-under-packet-loss)). A bot seat refreshes
an unchanged hold after 166 ms and a changed aim after 100 ms. An unplaced
bot waits 166 ms before it requests another spot. A player's pick goes
out before replaying any missed frames, even when the current frame spans no whole
tick. Reconnect and changes in seat ownership clear the remembered controls.

The room budgets valid LiveInput messages for each active seat a connection drives
at 120 per second, burst 240. A bot has its own allowance. General traffic, including
unowned and malformed inputs, keeps the connection limit of 60 per second, burst 120.
See [the input tests](../../crates/proto/tests/live_input_rate.rs). Clients never queue
omitted samples to send later. The room still logs every simulation tick. A long network
stall can still delay an action past the deadline.

On rustc 1.97.1, the zero-tick placement test failed 12 of 12 trials at `2ff30f1e`
under the original room limit. With the same limit and the new sender, it passed
20 of 20. The one-minute, six-seat input test checks each seat's own allowance at each frame.
The two-peer test runs the actual room and checks that neither connection was
rate limited, the bots acted and the live checkpoints agreed.

### Held controls under packet loss

The room repeats a seat's last buttons for 15 ticks (250 ms), then goes neutral. TCP resends a
lost message only once a later one is acknowledged, so on a sparse stream the stall is the send
interval plus one round trip. With the old 166 ms refresh one lost message outlasted the hold:
a held walk or hover stopped for about 100 ms at 40 ms RTT and 170 ms at 100 ms RTT, two to
nine times per minute of holding. A lost release kept the player walking as long.

The player's seat now refreshes every 50 ms, about 20 small messages a second against its
120/s allowance. The relay's hold, the wire format and bots' own refreshes are unchanged.
60 fps, one hour of holding and 2,181 releases per row, old → new:

| RTT | Loss | Lapses per minute held | Lapse p50 / p95, ticks | Release late p50 / p99, ms |
| :--- | :--- | :---: | :---: | :---: |
| 40 ms | 0 | 0 → 0 | none | 3 / 38 → 10 / 44 |
| 40 ms | 0.75 % | 2.29 → 0 | 6 / 8 → none | 3 / 67 → 11 / 76 |
| 40 ms | 1 % | 3.39 → 0 | 6 / 8 → none | 3 / 93 → 11 / 84 |
| 40 ms | 2.5 % | 8.31 → 0 | 6 / 8 → none | 4 / 195 → 12 / 101 |
| 100 ms | 0 | 0 → 0 | none | 2 / 37 → 10 / 44 |
| 100 ms | 0.75 % | 2.59 → 0.05 | 10 / 12 → 4 / 4 | 3 / 123 → 11 / 132 |
| 100 ms | 1 % | 3.07 → 0.10 | 10 / 12 → 2 / 2 | 3 / 147 → 11 / 140 |
| 100 ms | 2.5 % | 8.54 → 0.43 | 10 / 12 → 2 / 6 | 4 / 195 → 13 / 166 |

"Release late" is how long the room kept walking after the release could first have arrived.

- **Cost.** A release lands about 8 ms later at the median, because it sometimes queues one tick
  behind a refresh. At 100 ms RTT and 2.5 % loss, releases over 100 ms late rose from 5.7 % to
  7.7 % while the worst ones shrank.
- **Slow frames.** 147 ms frames with the browser's between-frame timer match 60 fps. Without that
  timer (the native build) the old refresh landed on every second frame, 294 ms apart, so a hold
  lapsed 166 times a minute with no loss at all. That is now 0. With 0.75–2.5 % loss such a client
  still lapses 3–10 times a minute for 4–8 ticks, since it can only send once a frame.
- **Why not a longer relay hold.** In a separate model of the same path, 30 ticks with the 166 ms
  refresh also stopped nearly all lapses, but at 1 % loss it raised the p99 late release from 138 to
  200 ms (40 ms RTT) and from 151 to 257 ms (100 ms RTT). A dropped connection would also walk on for
  500 ms instead of 250.

Tests and measurements: `live_trial_held_walk_survives_a_lost_refresh_and_a_lost_release` (the whole
client, one scripted loss at a time; it fails with the 166 ms refresh), and, with `--run-ignored only
--no-capture`, `netem_held_matrix` (the table; `HELD_SECS`, `NETEM_JOBS`) and `netem_held_client_check`
(the whole client at 2.5 % loss, which agrees with it). Not measured: P2P data channels, browsers' own
network stacks, and bots' holds.

### Five seconds offline on Sunken Orchard

In two early SIM 34 walks, the reconnect banner hid the action until fallback. Showing
the action alone still let one click miss the deadline. A second run placed the player
with only 13 ticks to spare. The current client sends the click before advancing the
backlog. Use the original seat, remaining lives and placement event as the checks.

On 2026-12-21, rustc 1.97.1 and the optimized web build, two muted Chromium pages
at 960 × 540 used the local two-relay proxy and Mesa. Run
`E2E_LIVE_AWAY_MS=5000 node scripts/ui-walk.mjs --e2e --live --arena "Sunken Orchard"`
with the local relay serving that build. No online event was injected. At tick 998 the guest
lost its connection for 5,158 ms and fell behind by 296 ticks. It caught up through the
sampled host tick in 1,904 ms including reconnect. Its click took effect at tick 1,425
on seat 1 with three lives, 105 ticks before the original 1,530 deadline.
All four clicks led to a chosen placement. Both pages reached tick 13,795 with a win
for seat 0, 115 checkpoints apiece and the same final live hash. These are observations
from a single stress run. The time left varies with frame rate and reconnect timing.

The same browser build passed `node scripts/ui-walk.mjs --p2p --live --arena "Helix Laboratory"`
on the same viewport. Both pages picked three times, then recorded the same outcome and
final live hash at tick 8,746 with 73 checkpoints. The host-leave and clipboard-denial
checks also passed. Neither network run recorded a console error.

### Remaining gaps
- The Live Trial builder owns automated Android Chrome and LTE/3G tests. The client lead owns
  hardware timing. Track both under [measurement owners](../playtest/coverage-map.md#measurement-owners).

## Measuring Live input delay without a human (AGENTS rule 14)

Two repeatable measurements, both headless:

- **Modelled network, in process.** `cargo nextest run -p client -E 'test(netem_matrix) | test(netem_bracket)'
  --run-ignored only --no-capture` (inside `nix develop`; `NETEM_SECS` sets the session length). The real
  `RoomCore`, `net::Session`, `Lockstep` and client live driver run over emulated links on a virtual clock:
  RTT/2 each way, ±5 ms jitter, and loss as TCP by retransmission timeout, TCP with fast recovery, a TCP sender
  modelled segment by segment (`Recovery::Tcp`, for sparse input), or an unreliable channel with redundancy, optionally in Gilbert-Elliott bursts. Every seat sends an id-tagged probe
  action every 333 ms and times its echo in its own log (the confirmed input delay); it also reports bundle
  inter-arrival gaps and the client buffer depth.
- **Own-movement prediction, same rig.** `netem_own_matrix` (`OWN_SECS`, `OWN_SEEDS`, `NETEM_JOBS`): press → first
  frame whose drawn body moves, corrections by cause, and hits where the drawn body was clear of the shot, at 40 and
  100 ms RTT and 0, 1 and 2.5 % loss, alone and among three Tactical bots. The sim's body is what a player sees with
  Instant Movement off, so one run judges each hit both ways. No result depends on the machine's speed: the first run of
  every row is repeated and must be equal in every number. `OWN_OUT=<dir>` keeps finished runs. `ca_bench --predict` times 12 predicted ticks.
- **Real kernel TCP.** `scripts/netem-live.sh --rtt 40 --loss 0.75 --seats 2 --secs 100` runs one relay and
  `artificers-cli live-probe` (N probe seats over native WebSockets) inside an unprivileged user and network
  namespace whose loopback has `tc netem` delay and loss, so Linux's own TCP recovery is exercised. It needs
  the `sch_netem` kernel module loaded on the host (the script checks and says so). `RELAY_BIN=path` runs
  another relay build for a before/after. One relay and no proxy: every loopback hop pays the delay, so the
  dev proxy would double the RTT.

- **Production from another region.** `scripts/live-probe-remote.sh iad 300` (or `fra`, any Fly region that still
  takes new Machines) builds a static `artificers-cli`, runs `live-probe https://artificers.fly.dev` for 300 s on
  one light Fly Machine in that region through `fly-dispatch compute run`, prints the summary and checks that no
  host is left up. A run costs a light Machine for about 7 minutes. First runs (2026-12-21, build 07bf9607, 2
  seats): from iad, echo p50 94 / p95 118 / p99 123 ms; from fra, 161 / 188 / 249 ms; bundles every 33 ms and no
  gap over 100 ms from either.

The dev proxy (`relay dev-proxy`) now sets `TCP_NODELAY` on both sides, as Fly's proxy does: without it, Nagle
held each small WebSocket frame, and through the proxy at 40 ms RTT the probe echo was 178 ms instead of 97 ms.
